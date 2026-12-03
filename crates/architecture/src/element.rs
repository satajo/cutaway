use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use crate::analyzer::AnalyzerName;
use crate::mark::Mark;

/// Identifies an [`Element`] within one [`crate::ArchitectureGraph`].
///
/// An id derives only from paths in the source tree, declaration kinds and
/// declaration names, so the graphs of two versions of one project align on
/// their ids. The scheme has three forms, each minted by a constructor of its
/// own:
///
/// - `.` is the root of the source tree ([`ElementId::root`]). No path
///   component can be named `.`, so the root's id collides with nothing.
/// - A directory or a file is its path from the root, its segments joined by
///   `/`, without a leading `./`: `crates/engine`,
///   `crates/engine/src/lib.rs` ([`ElementId::child`]).
/// - A declaration is `<file path>#<kind>:<name>`, its kind one of the tags
///   `type`, `function` and `module`, and its name qualified by the
///   declarations around it the way its language writes it: `Config::new`,
///   `Config.load` ([`ElementId::declaration`]).
///
/// Consumers only compare ids and never read them apart.
///
/// The text is shared: cloning an id does not copy it. Ids order, compare
/// and hash as their text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ElementId(Arc<str>);

const ROOT: &str = ".";

impl ElementId {
    /// Takes an id minted before, whole: one read back from storage or
    /// written out in full.
    pub fn new(id: impl Into<String>) -> Result<Self, InvalidElementId> {
        let id = id.into();
        if id.is_empty() {
            return Err(InvalidElementId::Empty);
        }
        Ok(Self(id.into()))
    }

    /// The root of the source tree.
    #[must_use]
    pub fn root() -> Self {
        Self(Arc::from(ROOT))
    }

    /// The entry named `segment` in the directory identified by `directory`.
    #[must_use]
    pub fn child(directory: &ElementId, segment: &PathSegment) -> Self {
        if directory.as_str() == ROOT {
            Self(Arc::from(segment.as_str()))
        } else {
            Self(format!("{directory}/{segment}").into())
        }
    }

    /// A declaration written in the file identified by `file`. The file and
    /// the kind keep same-named declarations of different files, or of
    /// different namespaces of one file, apart.
    #[must_use]
    pub fn declaration(file: &ElementId, kind: DeclarationKind, name: &ElementName) -> Self {
        Self(format!("{file}#{}:{name}", kind.tag()).into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidElementId {
    #[error("an element id must not be empty")]
    Empty,
}

/// One name in a directory: what a listing of the directory shows for one of
/// its entries. It is a whole name, never a path and never one of the names
/// that refer to a directory itself or to its parent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PathSegment(String);

impl PathSegment {
    pub fn new(segment: impl Into<String>) -> Result<Self, InvalidPathSegment> {
        let segment = segment.into();
        match segment.as_str() {
            "" => Err(InvalidPathSegment::Empty),
            "." => Err(InvalidPathSegment::CurrentDirectory),
            ".." => Err(InvalidPathSegment::ParentDirectory),
            text if text.contains('/') => Err(InvalidPathSegment::Separator { segment }),
            _ => Ok(Self(segment)),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PathSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidPathSegment {
    #[error("a path segment must not be empty")]
    Empty,
    #[error("a path segment must not be \".\"")]
    CurrentDirectory,
    #[error("a path segment must not be \"..\"")]
    ParentDirectory,
    #[error("the path segment \"{segment}\" must not contain \"/\"")]
    Separator { segment: String },
}

non_empty_text!(
    /// The human-facing name of an element: a directory or a file as it is
    /// named on disk, a declaration as its source names it. Unlike
    /// [`ElementId`], names carry no uniqueness guarantee.
    ElementName,
    InvalidElementName,
    "an element name"
);

impl From<PathSegment> for ElementName {
    fn from(segment: PathSegment) -> Self {
        Self(segment.0.into())
    }
}

/// The kinds of element the model holds: the directories and files of the
/// tree, and the declarations written in the files.
///
/// The declaration order is the order of the containment hierarchy, so every
/// ordering of kinds reads from the coarsest level down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ElementKind {
    /// One directory of the source tree, the root included. It contains the
    /// directories and files in it.
    Directory,
    /// One file of the source tree. It contains the declarations written in
    /// it.
    File,
    /// A module written inline in a file, such as Rust's `mod tests { .. }`.
    Module,
    /// A data or interface definition: a struct, an enum, a trait.
    Type,
    /// An executable unit: a function, a method, a procedure.
    Function,
}

/// The kinds of what is written inside a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclarationKind {
    Module,
    Type,
    Function,
}

impl DeclarationKind {
    /// The kind as it is written in a declaration's [`ElementId`].
    fn tag(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Type => "type",
            Self::Function => "function",
        }
    }
}

impl From<DeclarationKind> for ElementKind {
    fn from(kind: DeclarationKind) -> Self {
        match kind {
            DeclarationKind::Module => Self::Module,
            DeclarationKind::Type => Self::Type,
            DeclarationKind::Function => Self::Function,
        }
    }
}

/// What a file holds, condensed to one number, so two versions can ask "did
/// it change inside" without carrying the contents.
///
/// Equal fingerprints read as unchanged. The digest is deterministic across
/// platforms and runs, because graphs of different versions must align. The
/// honest limit: a hash collision reads as unchanged, which is the accepted
/// cost of not carrying contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fingerprint(u64);

impl Fingerprint {
    /// Digests the contents with FNV-1a 64, written out here because the
    /// domain depends on no hash crate.
    #[must_use]
    pub fn of(contents: &[u8]) -> Self {
        const OFFSET_BASIS: u64 = 14_695_981_039_346_656_037;
        const PRIME: u64 = 1_099_511_628_211;
        let mut digest = OFFSET_BASIS;
        for byte in contents {
            digest ^= u64::from(*byte);
            digest = digest.wrapping_mul(PRIME);
        }
        Self(digest)
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// One node of the architecture graph: a directory, a file, or a
/// declaration written in a file, under one id and one name.
///
/// Each of the three carries only what belongs to it: a directory its marks,
/// a file its fingerprint, a declaration its kind and the analyzer that read
/// it. The accessors answer for every element alike, with nothing where the
/// element is not of the form that carries the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub id: ElementId,
    name: ElementName,
    form: Form,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Form {
    Directory {
        marks: BTreeSet<Mark>,
    },
    File {
        fingerprint: Option<Fingerprint>,
    },
    Declaration {
        kind: DeclarationKind,
        analyzer: Option<AnalyzerName>,
    },
}

static NO_MARKS: BTreeSet<Mark> = BTreeSet::new();

impl Element {
    /// A directory, with the marks analyzers stated about it.
    #[must_use]
    pub fn directory(id: ElementId, name: ElementName, marks: BTreeSet<Mark>) -> Self {
        Self {
            id,
            name,
            form: Form::Directory { marks },
        }
    }

    /// A file. Its fingerprint is None where nobody read its contents, which
    /// is different from contents that are empty.
    #[must_use]
    pub fn file(id: ElementId, name: ElementName, fingerprint: Option<Fingerprint>) -> Self {
        Self {
            id,
            name,
            form: Form::File { fingerprint },
        }
    }

    /// A declaration written in a file. Its analyzer is None where no
    /// analyzer read it.
    #[must_use]
    pub fn declaration(
        id: ElementId,
        name: ElementName,
        kind: DeclarationKind,
        analyzer: Option<AnalyzerName>,
    ) -> Self {
        Self {
            id,
            name,
            form: Form::Declaration { kind, analyzer },
        }
    }

    #[must_use]
    pub fn kind(&self) -> ElementKind {
        match &self.form {
            Form::Directory { .. } => ElementKind::Directory,
            Form::File { .. } => ElementKind::File,
            Form::Declaration { kind, .. } => (*kind).into(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &ElementName {
        &self.name
    }

    /// The marks of a directory, in their order; none for a file or a
    /// declaration.
    #[must_use]
    pub fn marks(&self) -> &BTreeSet<Mark> {
        match &self.form {
            Form::Directory { marks } => marks,
            Form::File { .. } | Form::Declaration { .. } => &NO_MARKS,
        }
    }

    /// The fingerprint of a file that was read; None for any other element.
    #[must_use]
    pub fn fingerprint(&self) -> Option<Fingerprint> {
        match &self.form {
            Form::File { fingerprint } => *fingerprint,
            Form::Directory { .. } | Form::Declaration { .. } => None,
        }
    }

    /// The analyzer that read a declaration; None for a declaration no
    /// analyzer read and for a directory or a file, which the tree holds
    /// whatever any analyzer reads.
    #[must_use]
    pub fn analyzer(&self) -> Option<&AnalyzerName> {
        match &self.form {
            Form::Declaration { analyzer, .. } => analyzer.as_ref(),
            Form::Directory { .. } | Form::File { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mark::{Colour, MarkLabel, PackageName};

    #[test]
    fn an_element_id_must_not_be_empty() {
        assert_eq!(ElementId::new(""), Err(InvalidElementId::Empty));
    }

    #[test]
    fn the_root_is_identified_by_a_single_dot() {
        assert_eq!(ElementId::root(), id("."));
    }

    #[test]
    fn a_child_of_the_root_is_named_by_its_segment_alone() {
        assert_eq!(
            ElementId::child(&ElementId::root(), &segment("crates")),
            id("crates")
        );
    }

    #[test]
    fn a_deeper_child_is_its_path_from_the_root() {
        let engine = ElementId::child(&id("crates"), &segment("engine"));
        let lib = ElementId::child(
            &ElementId::child(&engine, &segment("src")),
            &segment("lib.rs"),
        );

        assert_eq!(engine, id("crates/engine"));
        assert_eq!(lib, id("crates/engine/src/lib.rs"));
    }

    #[test]
    fn a_declaration_id_names_its_file_its_kind_and_its_name() {
        let file = id("crates/engine/src/lib.rs");
        assert_eq!(
            [
                ElementId::declaration(&file, DeclarationKind::Module, &name("tests")),
                ElementId::declaration(&file, DeclarationKind::Type, &name("Config")),
                ElementId::declaration(&file, DeclarationKind::Function, &name("Config::new")),
            ],
            [
                id("crates/engine/src/lib.rs#module:tests"),
                id("crates/engine/src/lib.rs#type:Config"),
                id("crates/engine/src/lib.rs#function:Config::new"),
            ]
        );
    }

    #[test]
    fn a_path_segment_must_not_be_empty() {
        assert_eq!(PathSegment::new(""), Err(InvalidPathSegment::Empty));
    }

    #[test]
    fn a_path_segment_must_not_name_its_directory_or_the_parent() {
        assert_eq!(
            PathSegment::new("."),
            Err(InvalidPathSegment::CurrentDirectory)
        );
        assert_eq!(
            PathSegment::new(".."),
            Err(InvalidPathSegment::ParentDirectory)
        );
    }

    #[test]
    fn a_path_segment_must_not_contain_a_separator() {
        assert_eq!(
            PathSegment::new("src/lib.rs"),
            Err(InvalidPathSegment::Separator {
                segment: "src/lib.rs".to_owned()
            })
        );
    }

    #[test]
    fn a_path_segment_may_begin_with_dots() {
        assert_eq!(segment(".github").as_str(), ".github");
        assert_eq!(segment("...").as_str(), "...");
    }

    #[test]
    fn an_element_name_must_not_be_empty() {
        assert_eq!(ElementName::new(""), Err(InvalidElementName::Empty));
    }

    #[test]
    fn a_path_segment_names_an_element_as_it_is() {
        assert_eq!(ElementName::from(segment("lib.rs")), name("lib.rs"));
    }

    #[test]
    fn a_declaration_kind_reads_as_the_element_kind_of_the_same_name() {
        assert_eq!(
            [
                DeclarationKind::Module,
                DeclarationKind::Type,
                DeclarationKind::Function,
            ]
            .map(ElementKind::from),
            [
                ElementKind::Module,
                ElementKind::Type,
                ElementKind::Function
            ]
        );
    }

    #[test]
    fn a_directory_answers_with_its_marks_and_nothing_of_a_file_or_a_declaration() {
        let marks = BTreeSet::from([
            mark("Rust", "rust crate"),
            mark("TypeScript", "npm package"),
        ]);
        let directory = Element::directory(id("crates/engine"), name("engine"), marks.clone());

        assert_eq!(directory.kind(), ElementKind::Directory);
        assert_eq!(directory.name(), &name("engine"));
        assert_eq!(directory.marks(), &marks);
        assert_eq!(directory.fingerprint(), None);
        assert_eq!(directory.analyzer(), None);
    }

    #[test]
    fn a_file_answers_with_its_fingerprint_and_nothing_of_a_directory_or_a_declaration() {
        let fingerprint = Fingerprint::of(b"fn main() {}");
        let file = Element::file(id("src/main.rs"), name("main.rs"), Some(fingerprint));

        assert_eq!(file.kind(), ElementKind::File);
        assert_eq!(file.name(), &name("main.rs"));
        assert_eq!(file.fingerprint(), Some(fingerprint));
        assert!(file.marks().is_empty());
        assert_eq!(file.analyzer(), None);
    }

    #[test]
    fn a_declaration_answers_with_its_kind_and_analyzer_and_nothing_of_a_directory_or_a_file() {
        let rust = AnalyzerName::new("Rust").unwrap();
        let declaration = Element::declaration(
            id("src/main.rs#function:main"),
            name("main"),
            DeclarationKind::Function,
            Some(rust.clone()),
        );

        assert_eq!(declaration.kind(), ElementKind::Function);
        assert_eq!(declaration.name(), &name("main"));
        assert_eq!(declaration.analyzer(), Some(&rust));
        assert!(declaration.marks().is_empty());
        assert_eq!(declaration.fingerprint(), None);
    }

    #[test]
    fn the_same_contents_always_give_the_same_fingerprint() {
        assert_eq!(
            Fingerprint::of(b"fn main() {}"),
            Fingerprint::of(b"fn main() {}")
        );
    }

    #[test]
    fn different_contents_give_different_fingerprints() {
        assert_ne!(
            Fingerprint::of(b"fn main() {}"),
            Fingerprint::of(b"fn main() { run(); }")
        );
    }

    #[test]
    fn empty_contents_have_a_valid_and_stable_fingerprint() {
        assert_eq!(Fingerprint::of(b""), Fingerprint::of(b""));
        // The FNV-1a offset basis, so the digest is pinned across releases
        // and platforms alike.
        assert_eq!(Fingerprint::of(b"").to_string(), "cbf29ce484222325");
    }

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn name(text: &str) -> ElementName {
        ElementName::new(text).unwrap()
    }

    fn segment(text: &str) -> PathSegment {
        PathSegment::new(text).unwrap()
    }

    fn mark(analyzer: &str, label: &str) -> Mark {
        Mark {
            analyzer: AnalyzerName::new(analyzer).unwrap(),
            label: MarkLabel::new(label).unwrap(),
            package: PackageName::new("acme-engine").unwrap(),
            colour: Colour {
                red: 0,
                green: 0,
                blue: 0,
            },
        }
    }
}
