use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroUsize;

use cutaway_architecture::{
    AnalyzerName, Colour, DeclarationKind, DependencyKind, ElementId, ElementName, MarkLabel,
    PackageName,
};

use crate::analysis::WorkerUnavailable;
use crate::ports::progress::ProgressObserver;
use crate::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

/// Driven port: reads one language ecosystem out of one version of a
/// project's sources.
///
/// The directory tree is the structure of every project, and the core builds
/// it from the files alone: every directory and every file stands in the
/// graph under its name on disk, whatever any analyzer reads. An analyzer
/// only adds to that tree, and it says what it read in terms of the tree -
/// directories, files, and declarations in files.
///
/// An analyzer reads in five parts, and the core runs them:
///
/// ```text
///   survey   all files        -> what the project declares, which files
///                                the analyzer reads
///   read     one file each    -> what that file says, knowing the survey
///                                and nothing any other file says
///   index    survey and every reading, in file order
///                             -> what the files say across each other
///   witness  one reading each -> what that file depends on, knowing the
///                                survey and the index and nothing any
///                                other file witnesses
///   resolve  survey, index, every reading and every witness, in file order
///                             -> the structure: marks, declarations,
///                                dependencies
/// ```
///
/// The survey reads the project as a whole - manifests, which files are the
/// ecosystem's own and where each belongs. Reading one file uses the survey
/// and nothing else, so files are read independently of each other, on
/// several threads at once.
/// Resolving needs project-wide knowledge (which packages exist, which file
/// a module path leads to, what every file declares). The index gathers
/// what only the readings together say; witnessing then works out each
/// file's dependencies against the survey and the index alone, so files are
/// witnessed independently of each other, on several threads at once, too.
/// Resolving comes last and folds every witness together in file order.
/// The gaps of an analysis are the survey's, then each read file's in file
/// order, then the resolution's.
///
/// Contract, enforced by the inspector where possible:
/// - An analyzer never mints an element id and never names itself on a
///   result. The core derives every id from the paths, kinds and names a
///   result states, and stamps [`SourceAnalyzer::name`] on every mark,
///   declaration, dependency and gap.
/// - A mark states that a directory is a package a manifest declares. A
///   directory carries any number of marks, from one analyzer or several,
///   and they never compete. A mark changes nothing about its directory.
/// - A declaration stands in its file, or inside the declaration of the same
///   file it is written in. A nested declaration's name is qualified the way
///   its language writes it (`Config::new`, `Config.load`), so the names of
///   one kind stay unique within a file however deep declarations nest. Two
///   declarations of one file, kind and name fail inspection.
/// - An import starts at a file or at a declaration in a file, and ends at
///   the most specific thing it names: a declaration, else a file, else a
///   directory. A declared dependency starts at its manifest and ends at the
///   directory marked as the package it names, or at a file where the
///   manifest names one. Only what lies in the tree is
///   the end of a dependency. The same dependency read twice is one
///   dependency with two origins.
/// - Every directory, file and declaration a result names must stand in the
///   tree, and a declaration must not lie inside itself: inspection fails on
///   a result that breaks this, because the analyzer is wrong rather than
///   the sources.
/// - Analysis never fails. Input an analyzer cannot read is a gap in what it
///   read, declared as such ([`AnalysisGap`]) and never silently dropped:
///   whatever stands around the unreadable part is still read, and the
///   picture says where it is thin. A file the analyzer reads and cannot
///   decode is still a file read: its reading is empty and carries the gap.
pub trait SourceAnalyzer: Send + Sync {
    /// What the analyzer knows of the project as a whole before it reads
    /// any one file. Every file's reading consults it at once.
    type Survey: Sync;

    /// What the analyzer read out of one file. Every file is witnessed from
    /// its own reading at once.
    type Reading: Send + Sync;

    /// What the files say across each other, gathered from every reading
    /// before any file is witnessed. Every file's witness consults it at
    /// once.
    type Index: Sync;

    /// What the analyzer witnessed in one file's reading.
    type Witness: Send;

    /// The name every result of this analyzer carries: "Rust", "Go".
    fn name(&self) -> AnalyzerName;

    /// Reads what the project declares as a whole, out of all of its files.
    fn survey(&self, files: &[SourceFile]) -> Surveyed<Self::Survey>;

    /// Whether the analyzer reads the file at this path. Only the files it
    /// reads reach [`SourceAnalyzer::read`].
    fn reads(&self, survey: &Self::Survey, path: &SourcePath) -> bool;

    /// Reads one file, knowing the survey and nothing any other file says.
    fn read(&self, survey: &Self::Survey, file: &SourceFile) -> FileReading<Self::Reading>;

    /// Gathers what the readings of every file read, in file order, say
    /// across each other.
    fn index(&self, survey: &Self::Survey, readings: &[Self::Reading]) -> Self::Index;

    /// Witnesses one file's reading, knowing the survey and the index and
    /// nothing any other file witnesses.
    fn witness(
        &self,
        survey: &Self::Survey,
        index: &Self::Index,
        reading: &Self::Reading,
    ) -> Self::Witness;

    /// Turns the survey, the index, and the reading and the witness of every
    /// file read, in file order, into the structure: the witness at each
    /// position is that of the reading at the same position. The gaps it
    /// returns are those only the whole shows; the survey's and the files'
    /// own come before them.
    fn resolve(
        &self,
        survey: Self::Survey,
        index: Self::Index,
        readings: Vec<Self::Reading>,
        witnesses: Vec<Self::Witness>,
    ) -> SourceStructure;
}

/// A [`SourceAnalyzer`] whatever its survey and its readings are, so one
/// list holds the analyzers of every ecosystem. Every source analyzer is one.
pub trait AnySourceAnalyzer: Send + Sync {
    /// The name every result of this analyzer carries.
    fn name(&self) -> AnalyzerName;

    /// Everything the analyzer reads out of the files, as
    /// [`crate::analyze`] runs it, reading and witnessing files on `workers`
    /// threads and telling the observer each step and each file read.
    fn analyze(
        &self,
        files: &[SourceFile],
        workers: NonZeroUsize,
        observer: &dyn ProgressObserver,
    ) -> Result<SourceStructure, WorkerUnavailable>;
}

impl<A: SourceAnalyzer> AnySourceAnalyzer for A {
    fn name(&self) -> AnalyzerName {
        SourceAnalyzer::name(self)
    }

    fn analyze(
        &self,
        files: &[SourceFile],
        workers: NonZeroUsize,
        observer: &dyn ProgressObserver,
    ) -> Result<SourceStructure, WorkerUnavailable> {
        crate::analysis::run(self, files, workers, observer)
    }
}

/// What a survey found, and everywhere it could not read the project as a
/// whole.
#[derive(Debug)]
pub struct Surveyed<S> {
    pub survey: S,
    pub gaps: Vec<AnalysisGap>,
}

/// What one file said, and everywhere in it the analyzer could not read.
#[derive(Debug)]
pub struct FileReading<R> {
    pub reading: R,
    pub gaps: Vec<AnalysisGap>,
}

/// Everything one analyzer read out of a source tree, and everywhere it
/// could not read what stands there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceStructure {
    pub marks: Vec<DirectoryMark>,
    pub declarations: Vec<Declaration>,
    pub dependencies: Vec<Dependency>,
    pub gaps: Vec<AnalysisGap>,
}

/// A directory is a package a manifest declares: what the mark reads as, the
/// colour it is painted in, and the name the manifest gives the package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DirectoryMark {
    pub directory: DirectoryPath,
    pub label: MarkLabel,
    pub package: PackageName,
    pub colour: Colour,
}

/// Something written in a file: a type, a function, or a module written
/// inline. Its name is qualified by the declarations around it the way its
/// language writes it, and it is both the element's name and the name in the
/// element's id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Declaration {
    pub file: SourcePath,
    pub kind: DeclarationKind,
    pub name: ElementName,
    /// The declaration of the same file this one is written inside; None for
    /// one written directly in the file.
    pub enclosing: Option<Enclosing>,
}

impl Declaration {
    /// How a dependency or another declaration refers to this one.
    #[must_use]
    pub fn reference(&self) -> DeclarationRef {
        DeclarationRef {
            file: self.file.clone(),
            kind: self.kind,
            name: self.name.clone(),
        }
    }

    /// The declaration this one is written inside, in its own file.
    #[must_use]
    pub fn enclosing_reference(&self) -> Option<DeclarationRef> {
        self.enclosing.as_ref().map(|enclosing| DeclarationRef {
            file: self.file.clone(),
            kind: enclosing.kind,
            name: enclosing.name.clone(),
        })
    }
}

/// The declaration another one is written inside. It lies in the file of
/// the declaration it encloses, so it names no file of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Enclosing {
    pub kind: DeclarationKind,
    pub name: ElementName,
}

/// One declaration, named by its file, its kind and its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeclarationRef {
    pub file: SourcePath,
    pub kind: DeclarationKind,
    pub name: ElementName,
}

impl DeclarationRef {
    /// The id of the declaration's element.
    #[must_use]
    pub fn element_id(&self) -> ElementId {
        ElementId::declaration(&self.file.element_id(), self.kind, &self.name)
    }
}

impl fmt::Display for DeclarationRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            DeclarationKind::Module => "module",
            DeclarationKind::Type => "type",
            DeclarationKind::Function => "function",
        };
        write!(f, "the {kind} {} in {}", self.name, self.file)
    }
}

/// One thing in the tree depending on another, as an analyzer read it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dependency {
    /// Code in a file uses something.
    Import {
        from: DependencyStart,
        to: DependencyEnd,
    },
    /// A manifest declares that its package depends on the package of a
    /// marked directory, or on a file, in any section of the manifest.
    Declared {
        manifest: SourcePath,
        to: DeclaredEnd,
    },
}

impl Dependency {
    #[must_use]
    pub fn kind(&self) -> DependencyKind {
        match self {
            Self::Import { .. } => DependencyKind::Import,
            Self::Declared { .. } => DependencyKind::Declared,
        }
    }

    #[must_use]
    pub fn start(&self) -> DependencyStart {
        match self {
            Self::Import { from, .. } => from.clone(),
            Self::Declared { manifest, .. } => DependencyStart::File(manifest.clone()),
        }
    }

    #[must_use]
    pub fn end(&self) -> DependencyEnd {
        match self {
            Self::Import { to, .. } => to.clone(),
            Self::Declared { to, .. } => match to {
                DeclaredEnd::Package(directory) => DependencyEnd::Directory(directory.clone()),
                DeclaredEnd::File(path) => DependencyEnd::File(path.clone()),
            },
        }
    }
}

/// Where a declared dependency ends: what a manifest names, a package by its
/// marked directory or a file. A manifest never names a declaration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeclaredEnd {
    Package(DirectoryPath),
    File(SourcePath),
}

/// Where a dependency starts: the file that says it, or the declaration in
/// that file that says it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyStart {
    File(SourcePath),
    Declaration(DeclarationRef),
}

impl DependencyStart {
    #[must_use]
    pub fn element_id(&self) -> ElementId {
        match self {
            Self::File(path) => path.element_id(),
            Self::Declaration(declaration) => declaration.element_id(),
        }
    }
}

impl fmt::Display for DependencyStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "the file {path}"),
            Self::Declaration(declaration) => declaration.fmt(f),
        }
    }
}

/// Where a dependency ends: the most specific thing it names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyEnd {
    Declaration(DeclarationRef),
    File(SourcePath),
    Directory(DirectoryPath),
}

impl DependencyEnd {
    #[must_use]
    pub fn element_id(&self) -> ElementId {
        match self {
            Self::Declaration(declaration) => declaration.element_id(),
            Self::File(path) => path.element_id(),
            Self::Directory(path) => path.element_id(),
        }
    }
}

impl fmt::Display for DependencyEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declaration(declaration) => declaration.fmt(f),
            Self::File(path) => write!(f, "the file {path}"),
            Self::Directory(path) => write_directory(f, path),
        }
    }
}

/// A directory as a sentence names it, the root by its role because its
/// path is empty.
pub(crate) fn write_directory(f: &mut fmt::Formatter<'_>, path: &DirectoryPath) -> fmt::Result {
    if *path == DirectoryPath::root() {
        f.write_str("the root directory")
    } else {
        write!(f, "the directory {path}")
    }
}

/// One place an analyzer could not read the sources, and what it therefore
/// left out of the picture.
///
/// A gap is no failure: the analysis went on around it. It is the analyzer
/// declaring the limit of its own reading, so a reader is never shown a
/// partial picture as a whole one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisGap {
    pub path: SourcePath,
    pub reason: GapReason,
}

/// The place and the reason as one line: "path: reason". A gap is read
/// wherever it surfaces - a panel beside the picture, a driver answering a
/// scenario - and it says the same thing in every one of them, so the
/// phrasing stands with the type rather than with each reader of it.
impl fmt::Display for AnalysisGap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_gap(f, &self.path, &self.reason)
    }
}

/// The one line every gap reads as, whoever carries it.
pub(crate) fn write_gap(
    f: &mut fmt::Formatter<'_>,
    path: &SourcePath,
    reason: &GapReason,
) -> fmt::Result {
    write!(f, "{path}: {reason}")
}

/// Why one file yielded less than it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GapReason {
    /// The file is not valid UTF-8; the analyzer read none of it.
    NonUtf8Text,
    /// The file holds syntax the grammar cannot read; everything outside the
    /// unreadable regions was read. The position is that of the first such
    /// region, 1-based, for the reader hunting the construct. The count says
    /// how many regions the grammar marked, which is a floor rather than a
    /// tally: error recovery swallows what follows a break into the same
    /// region, so several broken constructs often come out as one - it
    /// tells a lone break from more of them, never how many there are.
    SyntaxErrors {
        line: usize,
        column: usize,
        regions: usize,
    },
    /// A manifest that could not be understood. The mark of the package it
    /// would have declared and the dependencies it declares are absent from
    /// the picture; its directory and files stand as they are.
    ManifestUnreadable { detail: String },
    /// One part of a manifest that could not be understood - a dependency
    /// entry, a section, a block - while everything else in it was: the
    /// detail names the part. What that part declares is absent from the
    /// picture; the mark of the manifest's package and everything else it
    /// declares stand.
    ManifestPartUnreadable { detail: String },
    /// Two files define the same module. Both stand in the tree as files,
    /// but imports of that module are not followed, because nothing tells
    /// which of the two the language reads.
    ConflictingDefinitions { other: SourcePath },
    /// Two or more packages of one ecosystem share a name. An import or a
    /// manifest naming it cannot be told which of them it means, so no
    /// dependency is drawn for that name. Each manifest involved carries
    /// one such gap, naming the others.
    SharedPackageName {
        name: PackageName,
        others: OtherManifests,
    },
    /// An import that could mean more than one place in the tree. Nothing
    /// tells which of them the language reads, so no dependency is drawn for
    /// it. The gap stands at the importing file.
    AmbiguousImport {
        import: String,
        candidates: ImportCandidates,
    },
}

impl fmt::Display for GapReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUtf8Text => write!(f, "not valid UTF-8, so nothing in it was read"),
            Self::SyntaxErrors {
                line,
                column,
                regions: 1,
            } => write!(
                f,
                "syntax the language cannot read at line {line}, column {column}; \
                 everything around it was read"
            ),
            Self::SyntaxErrors { line, column, .. } => write!(
                f,
                "syntax the language cannot read at line {line}, column {column}, \
                 and further syntax it could not read after that; everything \
                 around them was read"
            ),
            Self::ManifestUnreadable { detail } => write!(
                f,
                "a manifest that cannot be read, so its package is not marked and \
                 none of its dependencies is drawn: {detail}"
            ),
            Self::ManifestPartUnreadable { detail } => write!(
                f,
                "a part of the manifest that cannot be read, so nothing it declares \
                 is drawn; everything else in the manifest was read: {detail}"
            ),
            Self::ConflictingDefinitions { other } => write!(
                f,
                "the same module is defined here and in {other}, so imports of it \
                 are not followed"
            ),
            Self::SharedPackageName { name, others } => write!(
                f,
                "the package name {name} is shared with {others}, so no dependency \
                 on that name is drawn"
            ),
            Self::AmbiguousImport { import, candidates } => write!(
                f,
                "the import of {import} could mean {candidates}, so no dependency \
                 is drawn for it"
            ),
        }
    }
}

/// The manifests besides the one a gap stands at that declare a shared
/// package name: at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherManifests(BTreeSet<SourcePath>);

impl OtherManifests {
    pub fn new(manifests: impl IntoIterator<Item = SourcePath>) -> Result<Self, NoOtherManifest> {
        let manifests: BTreeSet<SourcePath> = manifests.into_iter().collect();
        if manifests.is_empty() {
            return Err(NoOtherManifest);
        }
        Ok(Self(manifests))
    }

    pub fn iter(&self) -> impl Iterator<Item = &SourcePath> {
        self.0.iter()
    }
}

impl fmt::Display for OtherManifests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let listed: Vec<&str> = self.0.iter().map(SourcePath::as_str).collect();
        f.write_str(&listed.join(", "))
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("a shared package name is shared with at least one other manifest")]
pub struct NoOtherManifest;

/// One place in the tree an ambiguous import could mean.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImportCandidate {
    File(SourcePath),
    Directory(DirectoryPath),
}

impl ImportCandidate {
    fn path_text(&self) -> &str {
        match self {
            Self::File(path) => path.as_str(),
            Self::Directory(path) => path.as_str(),
        }
    }

    /// Breaks the tie between a file and a directory of the same path text.
    fn kind_rank(&self) -> u8 {
        match self {
            Self::File(_) => 0,
            Self::Directory(_) => 1,
        }
    }
}

/// Path order, as a reader scans a list of places: by path text, and a file
/// before a directory of the same text.
impl Ord for ImportCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.path_text()
            .cmp(other.path_text())
            .then_with(|| self.kind_rank().cmp(&other.kind_rank()))
    }
}

impl PartialOrd for ImportCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for ImportCandidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "{path}"),
            Self::Directory(path) if *path == DirectoryPath::root() => {
                f.write_str("the root directory")
            }
            Self::Directory(path) => write!(f, "{path}"),
        }
    }
}

/// The places an ambiguous import could mean: at least two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCandidates(BTreeSet<ImportCandidate>);

impl ImportCandidates {
    pub fn new(
        candidates: impl IntoIterator<Item = ImportCandidate>,
    ) -> Result<Self, TooFewCandidates> {
        let candidates: BTreeSet<ImportCandidate> = candidates.into_iter().collect();
        if candidates.len() < 2 {
            return Err(TooFewCandidates);
        }
        Ok(Self(candidates))
    }

    pub fn iter(&self) -> impl Iterator<Item = &ImportCandidate> {
        self.0.iter()
    }
}

/// The candidates in path order: "a or b", "a, b or c".
impl fmt::Display for ImportCandidates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let last = self.0.len() - 1;
        for (index, candidate) in self.0.iter().enumerate() {
            match index {
                0 => {}
                _ if index == last => f.write_str(" or ")?,
                _ => f.write_str(", ")?,
            }
            write!(f, "{candidate}")?;
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("an ambiguous import could mean at least two places")]
pub struct TooFewCandidates;

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> SourcePath {
        SourcePath::new(text).unwrap()
    }

    fn name(text: &str) -> ElementName {
        ElementName::new(text).unwrap()
    }

    #[test]
    fn a_gap_names_the_file_before_the_reason() {
        let gap = AnalysisGap {
            path: path("src/broken.rs"),
            reason: GapReason::NonUtf8Text,
        };

        assert_eq!(
            gap.to_string(),
            format!("src/broken.rs: {}", GapReason::NonUtf8Text)
        );
    }

    #[test]
    fn a_lone_break_in_the_syntax_reads_differently_from_several() {
        let at = |regions| {
            GapReason::SyntaxErrors {
                line: 12,
                column: 5,
                regions,
            }
            .to_string()
        };

        let one = at(1);
        assert!(one.contains("line 12, column 5"), "{one}");
        assert!(
            !one.contains("further"),
            "a lone break points at itself and promises nothing beyond it: {one}"
        );
        assert!(
            at(3).contains("further"),
            "several breaks send the reader past the first one: {}",
            at(3)
        );
    }

    #[test]
    fn an_unreadable_part_of_a_manifest_reads_as_that_part_alone_with_the_rest_read() {
        let reason = GapReason::ManifestPartUnreadable {
            detail: "[dependencies] is not a table".to_owned(),
        };

        assert_eq!(
            reason.to_string(),
            "a part of the manifest that cannot be read, so nothing it declares is drawn; \
             everything else in the manifest was read: [dependencies] is not a table"
        );
    }

    #[test]
    fn a_shared_package_name_reads_with_the_name_and_every_other_manifest() {
        let reason = GapReason::SharedPackageName {
            name: PackageName::new("util").unwrap(),
            others: OtherManifests::new([path("b/package.json"), path("a/package.json")]).unwrap(),
        };

        assert_eq!(
            reason.to_string(),
            "the package name util is shared with a/package.json, b/package.json, \
             so no dependency on that name is drawn"
        );
    }

    #[test]
    fn a_shared_package_name_is_shared_with_at_least_one_other_manifest() {
        assert_eq!(OtherManifests::new([]), Err(NoOtherManifest));
    }

    #[test]
    fn an_ambiguous_import_reads_with_both_of_its_candidates() {
        let reason = GapReason::AmbiguousImport {
            import: "utils".to_owned(),
            candidates: ImportCandidates::new([
                ImportCandidate::File(path("b/utils.py")),
                ImportCandidate::File(path("a/utils.py")),
            ])
            .unwrap(),
        };

        assert_eq!(
            reason.to_string(),
            "the import of utils could mean a/utils.py or b/utils.py, \
             so no dependency is drawn for it"
        );
    }

    #[test]
    fn an_ambiguous_import_lists_its_candidates_in_path_order_whether_file_or_directory() {
        let reason = GapReason::AmbiguousImport {
            import: "utils".to_owned(),
            candidates: ImportCandidates::new([
                ImportCandidate::File(path("c/utils.py")),
                ImportCandidate::Directory(DirectoryPath::new("b/utils").unwrap()),
                ImportCandidate::File(path("a/utils.py")),
            ])
            .unwrap(),
        };

        assert_eq!(
            reason.to_string(),
            "the import of utils could mean a/utils.py, b/utils or c/utils.py, \
             so no dependency is drawn for it"
        );
    }

    #[test]
    fn an_ambiguous_import_could_mean_at_least_two_distinct_places() {
        let candidate = || ImportCandidate::File(path("a/utils.py"));

        assert_eq!(ImportCandidates::new([]), Err(TooFewCandidates));
        assert_eq!(ImportCandidates::new([candidate()]), Err(TooFewCandidates));
        assert_eq!(
            ImportCandidates::new([candidate(), candidate()]),
            Err(TooFewCandidates)
        );
    }

    #[test]
    fn a_declaration_is_identified_by_its_file_its_kind_and_its_name() {
        let declaration = Declaration {
            file: path("src/config.rs"),
            kind: DeclarationKind::Function,
            name: name("Config::new"),
            enclosing: None,
        };

        assert_eq!(
            declaration.reference().element_id().as_str(),
            "src/config.rs#function:Config::new"
        );
    }

    #[test]
    fn a_nested_declaration_lies_inside_a_declaration_of_its_own_file() {
        let declaration = Declaration {
            file: path("src/config.rs"),
            kind: DeclarationKind::Function,
            name: name("Config::new"),
            enclosing: Some(Enclosing {
                kind: DeclarationKind::Type,
                name: name("Config"),
            }),
        };

        assert_eq!(
            declaration.enclosing_reference(),
            Some(DeclarationRef {
                file: path("src/config.rs"),
                kind: DeclarationKind::Type,
                name: name("Config"),
            })
        );
    }

    #[test]
    fn a_declared_dependency_runs_from_its_manifest_to_the_package_directory() {
        let dependency = Dependency::Declared {
            manifest: path("app/Cargo.toml"),
            to: DeclaredEnd::Package(DirectoryPath::new("engine").unwrap()),
        };

        assert_eq!(dependency.kind(), DependencyKind::Declared);
        assert_eq!(
            dependency.start(),
            DependencyStart::File(path("app/Cargo.toml"))
        );
        assert_eq!(
            dependency.end(),
            DependencyEnd::Directory(DirectoryPath::new("engine").unwrap())
        );
    }

    #[test]
    fn a_declared_dependency_on_a_file_runs_from_its_manifest_to_that_file() {
        let dependency = Dependency::Declared {
            manifest: path("app/BUILD"),
            to: DeclaredEnd::File(path("engine/lib.py")),
        };

        assert_eq!(dependency.kind(), DependencyKind::Declared);
        assert_eq!(dependency.start(), DependencyStart::File(path("app/BUILD")));
        assert_eq!(dependency.end(), DependencyEnd::File(path("engine/lib.py")));
    }
}
