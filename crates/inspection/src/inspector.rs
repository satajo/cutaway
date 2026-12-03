use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroUsize;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, DependencyOrigin, Element, ElementId, ElementKind, GraphError,
    Mark, Relation, RelationKind,
};

use crate::analysis::{WorkerUnavailable, available_workers};
use crate::ports::progress::{InspectionStep, ProgressObserver};
use crate::ports::source_analyzer::{
    AnySourceAnalyzer, DeclarationRef, DependencyEnd, DependencyStart, GapReason, SourceStructure,
    write_directory, write_gap,
};
use crate::ports::source_tree::{DirectoryPath, SourcePath, SourceTree, SourceTreeError};
use crate::tree::Tree;

/// Builds the architecture graph of one version of a source tree.
///
/// The directory tree is the graph's structure: the root, named after the
/// source tree, every directory a file lies in, and every file with a
/// fingerprint of its contents, each contained in the directory it lies in.
/// What the analyzers read is added to that tree and changes none of it:
/// marks on the directories they name, declarations inside their files or
/// inside the declarations enclosing them, and dependencies between what
/// the tree holds. Each addition carries the name of the analyzer that read
/// it, and a dependency read twice - by two analyzers, or as an import and
/// as a declared dependency - is one relation with two origins.
///
/// Inspection is total: every file and directory stands in the graph
/// whatever the analyzers read. Where an analyzer could not read what
/// stands there, its reading is thin rather than absent, and every such
/// place comes out declared beside the graph.
///
/// Inspection fails when the sources cannot be read, when the machine will
/// not start a thread to read them on, when a result names a directory,
/// file or declaration the tree does not hold, when a declaration lies
/// inside itself, and when two declarations share one id.
///
/// The analyzers run one after another in the order of the list, each
/// reading its files on every core of the machine; what comes out is what
/// reading on one core yields. The observer is told each step as it begins
/// and each file as it is read.
pub fn inspect(
    tree: &dyn SourceTree,
    analyzers: &[&dyn AnySourceAnalyzer],
    observer: &dyn ProgressObserver,
) -> Result<Inspection, InspectionError> {
    inspect_on(tree, analyzers, available_workers(), observer)
}

/// Inspects as [`inspect`] does, each analyzer reading its files on
/// `workers` threads.
pub(crate) fn inspect_on(
    tree: &dyn SourceTree,
    analyzers: &[&dyn AnySourceAnalyzer],
    workers: NonZeroUsize,
    observer: &dyn ProgressObserver,
) -> Result<Inspection, InspectionError> {
    observer.step(InspectionStep::ReadingTree);
    let files = tree.files()?;
    let readings: Vec<Reading> = analyzers
        .iter()
        .map(|analyzer| {
            Ok(Reading {
                analyzer: analyzer.name(),
                structure: analyzer.analyze(&files, workers, observer)?,
            })
        })
        .collect::<Result<_, WorkerUnavailable>>()?;

    observer.step(InspectionStep::Assembling);
    let mut skeleton = Tree::of(&files);
    for reading in &readings {
        reading.mark(&mut skeleton)?;
    }
    let mut graph = skeleton.into_graph(&tree.name())?;
    for reading in &readings {
        reading.declare(&mut graph)?;
    }
    reject_declarations_inside_themselves(&readings)?;
    for reading in &readings {
        reading.nest(&mut graph)?;
    }
    for reading in &readings {
        reading.depend(&mut graph)?;
    }
    let gaps = readings.into_iter().flat_map(Reading::into_gaps).collect();
    Ok(Inspection { graph, gaps })
}

/// One reading of one version of a project: the architecture, and every place
/// the sources held something an analyzer could not read.
///
/// The two travel together because they answer one question. A picture built
/// on a partial read is still a picture worth showing, and it may only be
/// shown by someone who can say where it is thin.
#[derive(Debug, PartialEq, Eq)]
pub struct Inspection {
    pub graph: ArchitectureGraph,
    pub gaps: Vec<DeclaredGap>,
}

/// A gap as it leaves an inspection: the place, the reason, and the
/// analyzer that declared it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredGap {
    pub analyzer: AnalyzerName,
    pub path: SourcePath,
    pub reason: GapReason,
}

/// The place and the reason as one line, "path: reason", the same line the
/// analyzer's own gap reads as.
impl fmt::Display for DeclaredGap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_gap(f, &self.path, &self.reason)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InspectionError {
    #[error(transparent)]
    Source(#[from] SourceTreeError),
    #[error(transparent)]
    Worker(#[from] WorkerUnavailable),
    #[error("the {analyzer} analyzer {missing}, which the sources do not hold")]
    Missing {
        analyzer: AnalyzerName,
        missing: Missing,
    },
    #[error("the {analyzer} analyzer reads {declaration} as written inside itself")]
    InsideItself {
        analyzer: AnalyzerName,
        declaration: DeclarationRef,
    },
    #[error("the inspected sources describe an inconsistent architecture")]
    Inconsistent {
        #[from]
        source: GraphError,
    },
}

/// What an analyzer result names that the tree does not hold, by the part
/// of the result that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    MarkedDirectory(DirectoryPath),
    DeclaringFile(SourcePath),
    EnclosingDeclaration(DeclarationRef),
    DependencyStart(DependencyStart),
    DependencyEnd(DependencyEnd),
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MarkedDirectory(directory) => {
                f.write_str("marks ")?;
                write_directory(f, directory)
            }
            Self::DeclaringFile(file) => write!(f, "declares something in the file {file}"),
            Self::EnclosingDeclaration(declaration) => {
                write!(f, "declares something inside {declaration}")
            }
            Self::DependencyStart(start) => write!(f, "reads a dependency from {start}"),
            Self::DependencyEnd(end) => write!(f, "reads a dependency on {end}"),
        }
    }
}

/// What one analyzer read, under its name.
struct Reading {
    analyzer: AnalyzerName,
    structure: SourceStructure,
}

impl Reading {
    fn mark(&self, tree: &mut Tree<'_>) -> Result<(), InspectionError> {
        for mark in &self.structure.marks {
            tree.marks_of(&mark.directory)
                .ok_or_else(|| self.missing(Missing::MarkedDirectory(mark.directory.clone())))?
                .insert(Mark {
                    analyzer: self.analyzer.clone(),
                    label: mark.label.clone(),
                    package: mark.package.clone(),
                    colour: mark.colour,
                });
        }
        Ok(())
    }

    fn declare(&self, graph: &mut ArchitectureGraph) -> Result<(), InspectionError> {
        for declaration in &self.structure.declarations {
            if !holds(graph, &declaration.file.element_id(), ElementKind::File) {
                return Err(self.missing(Missing::DeclaringFile(declaration.file.clone())));
            }
            graph.add_element(Element::declaration(
                declaration.reference().element_id(),
                declaration.name.clone(),
                declaration.kind,
                Some(self.analyzer.clone()),
            ))?;
        }
        Ok(())
    }

    /// Places every declaration in its file or inside its enclosing
    /// declaration, once every analyzer's declarations stand in the graph.
    fn nest(&self, graph: &mut ArchitectureGraph) -> Result<(), InspectionError> {
        for declaration in &self.structure.declarations {
            let holder = match declaration.enclosing_reference() {
                None => declaration.file.element_id(),
                Some(enclosing) => {
                    let id = enclosing.element_id();
                    if !holds(graph, &id, enclosing.kind.into()) {
                        return Err(self.missing(Missing::EnclosingDeclaration(enclosing)));
                    }
                    id
                }
            };
            graph.add_relation(Relation {
                from: holder,
                to: declaration.reference().element_id(),
                kind: RelationKind::Contains,
            })?;
        }
        Ok(())
    }

    fn depend(&self, graph: &mut ArchitectureGraph) -> Result<(), InspectionError> {
        for dependency in &self.structure.dependencies {
            let start = dependency.start();
            let from = start.element_id();
            if !holds(graph, &from, start_kind(&start)) {
                return Err(self.missing(Missing::DependencyStart(start)));
            }
            let end = dependency.end();
            let to = end.element_id();
            if !holds(graph, &to, end_kind(&end)) {
                return Err(self.missing(Missing::DependencyEnd(end)));
            }
            graph.record_dependency(
                from,
                to,
                DependencyOrigin {
                    analyzer: self.analyzer.clone(),
                    kind: dependency.kind(),
                },
            )?;
        }
        Ok(())
    }

    fn into_gaps(self) -> impl Iterator<Item = DeclaredGap> {
        let analyzer = self.analyzer;
        self.structure.gaps.into_iter().map(move |gap| DeclaredGap {
            analyzer: analyzer.clone(),
            path: gap.path,
            reason: gap.reason,
        })
    }

    fn missing(&self, missing: Missing) -> InspectionError {
        InspectionError::Missing {
            analyzer: self.analyzer.clone(),
            missing,
        }
    }
}

/// Fails on a chain of enclosing declarations that never reaches a file. A
/// chain longer than the number of nested declarations has gone round, and
/// the declaration it stands on then lies in the round.
fn reject_declarations_inside_themselves(readings: &[Reading]) -> Result<(), InspectionError> {
    let enclosing: BTreeMap<DeclarationRef, (DeclarationRef, &AnalyzerName)> = readings
        .iter()
        .flat_map(|reading| {
            reading
                .structure
                .declarations
                .iter()
                .filter_map(|declaration| {
                    Some((
                        declaration.reference(),
                        (declaration.enclosing_reference()?, &reading.analyzer),
                    ))
                })
        })
        .collect();
    for start in enclosing.keys() {
        let mut current = start;
        for _ in 0..=enclosing.len() {
            match enclosing.get(current) {
                Some((holder, _)) => current = holder,
                None => break,
            }
        }
        if let Some((_, analyzer)) = enclosing.get(current) {
            return Err(InspectionError::InsideItself {
                analyzer: (*analyzer).clone(),
                declaration: current.clone(),
            });
        }
    }
    Ok(())
}

fn holds(graph: &ArchitectureGraph, id: &ElementId, kind: ElementKind) -> bool {
    graph
        .element(id)
        .is_some_and(|element| element.kind() == kind)
}

fn start_kind(start: &DependencyStart) -> ElementKind {
    match start {
        DependencyStart::File(_) => ElementKind::File,
        DependencyStart::Declaration(declaration) => declaration.kind.into(),
    }
}

fn end_kind(end: &DependencyEnd) -> ElementKind {
    match end {
        DependencyEnd::Declaration(declaration) => declaration.kind.into(),
        DependencyEnd::File(_) => ElementKind::File,
        DependencyEnd::Directory(_) => ElementKind::Directory,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use cutaway_architecture::{
        Colour, DeclarationKind, DependencyKind, ElementName, Fingerprint, MarkLabel, PackageName,
    };

    use super::*;
    use crate::ports::progress::Unobserved;
    use crate::ports::source_analyzer::{
        AnalysisGap, Declaration, DeclaredEnd, Dependency, DirectoryMark, Enclosing, FileReading,
        SourceAnalyzer, Surveyed,
    };
    use crate::ports::source_tree::{ProjectName, SourceFile};

    #[derive(Debug, Default)]
    struct FakeTree {
        files: Vec<SourceFile>,
    }

    impl FakeTree {
        fn holding(files: &[(&str, &str)]) -> Self {
            Self {
                files: files
                    .iter()
                    .map(|(path, contents)| SourceFile {
                        path: SourcePath::new(*path).unwrap(),
                        contents: contents.as_bytes().to_vec(),
                    })
                    .collect(),
            }
        }
    }

    impl SourceTree for FakeTree {
        fn name(&self) -> ProjectName {
            ProjectName::new("fixture").unwrap()
        }

        fn files(&self) -> Result<Vec<SourceFile>, SourceTreeError> {
            Ok(self.files.clone())
        }
    }

    struct FakeAnalyzer {
        name: &'static str,
        structure: SourceStructure,
    }

    impl FakeAnalyzer {
        fn named(name: &'static str) -> Self {
            Self {
                name,
                structure: SourceStructure::default(),
            }
        }

        fn marking(mut self, directory: &str, package: &str) -> Self {
            self.structure.marks.push(DirectoryMark {
                directory: DirectoryPath::new(directory).unwrap(),
                label: MarkLabel::new(format!("{} package", self.name)).unwrap(),
                package: PackageName::new(package).unwrap(),
                colour: COLOUR,
            });
            self
        }

        fn declaring(mut self, declaration: Declaration) -> Self {
            self.structure.declarations.push(declaration);
            self
        }

        fn depending(mut self, dependency: Dependency) -> Self {
            self.structure.dependencies.push(dependency);
            self
        }

        fn missing_out(mut self, path: &str) -> Self {
            self.structure.gaps.push(AnalysisGap {
                path: SourcePath::new(path).unwrap(),
                reason: GapReason::NonUtf8Text,
            });
            self
        }
    }

    /// Reads no file; its whole structure is what it resolves to.
    impl SourceAnalyzer for FakeAnalyzer {
        type Survey = ();
        type Reading = ();
        type Index = ();
        type Witness = ();

        fn name(&self) -> AnalyzerName {
            AnalyzerName::new(self.name).unwrap()
        }

        fn survey(&self, _files: &[SourceFile]) -> Surveyed<()> {
            Surveyed {
                survey: (),
                gaps: Vec::new(),
            }
        }

        fn reads(&self, (): &(), _path: &SourcePath) -> bool {
            false
        }

        fn read(&self, (): &(), _file: &SourceFile) -> FileReading<()> {
            unreachable!("the fake analyzer reads no file")
        }

        fn index(&self, (): &(), _readings: &[()]) {}

        fn witness(&self, (): &(), (): &(), (): &()) {
            unreachable!("the fake analyzer reads no file")
        }

        fn resolve(
            &self,
            (): (),
            (): (),
            _readings: Vec<()>,
            _witnesses: Vec<()>,
        ) -> SourceStructure {
            self.structure.clone()
        }
    }

    const COLOUR: Colour = Colour {
        red: 1,
        green: 2,
        blue: 3,
    };

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn path(text: &str) -> SourcePath {
        SourcePath::new(text).unwrap()
    }

    fn directory(text: &str) -> DirectoryPath {
        DirectoryPath::new(text).unwrap()
    }

    fn analyzer(name: &str) -> AnalyzerName {
        AnalyzerName::new(name).unwrap()
    }

    fn function(file: &str, name: &str) -> Declaration {
        Declaration {
            file: path(file),
            kind: DeclarationKind::Function,
            name: ElementName::new(name).unwrap(),
            enclosing: None,
        }
    }

    fn written_inside(declaration: Declaration, kind: DeclarationKind, name: &str) -> Declaration {
        Declaration {
            enclosing: Some(Enclosing {
                kind,
                name: ElementName::new(name).unwrap(),
            }),
            ..declaration
        }
    }

    fn reference(file: &str, kind: DeclarationKind, name: &str) -> DeclarationRef {
        DeclarationRef {
            file: path(file),
            kind,
            name: ElementName::new(name).unwrap(),
        }
    }

    fn import(from: DependencyStart, to: DependencyEnd) -> Dependency {
        Dependency::Import { from, to }
    }

    fn inspected(tree: &FakeTree, analyzers: &[&dyn AnySourceAnalyzer]) -> ArchitectureGraph {
        inspect(tree, analyzers, &Unobserved).unwrap().graph
    }

    fn contains(graph: &ArchitectureGraph, from: &str, to: &str) -> bool {
        graph.holds(&Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::Contains,
        })
    }

    fn origins(graph: &ArchitectureGraph, from: &str, to: &str) -> BTreeSet<DependencyOrigin> {
        graph
            .origins(&Relation {
                from: id(from),
                to: id(to),
                kind: RelationKind::DependsOn,
            })
            .clone()
    }

    fn origin(name: &str, kind: DependencyKind) -> DependencyOrigin {
        DependencyOrigin {
            analyzer: analyzer(name),
            kind,
        }
    }

    fn mark(analyzer_name: &str, package: &str) -> Mark {
        Mark {
            analyzer: analyzer(analyzer_name),
            label: MarkLabel::new(format!("{analyzer_name} package")).unwrap(),
            package: PackageName::new(package).unwrap(),
            colour: COLOUR,
        }
    }

    fn missing(result: Result<Inspection, InspectionError>) -> (AnalyzerName, Missing) {
        match result {
            Err(InspectionError::Missing { analyzer, missing }) => (analyzer, missing),
            other => panic!("expected the inspection to fail on a missing place: {other:?}"),
        }
    }

    #[test]
    fn the_root_is_a_directory_named_after_the_source_tree() {
        let graph = inspected(&FakeTree::default(), &[]);

        let root = graph.element(&ElementId::root()).unwrap();
        assert_eq!(root.kind(), ElementKind::Directory);
        assert_eq!(root.name().as_str(), "fixture");
    }

    #[test]
    fn an_empty_tree_is_just_its_root() {
        let graph = inspected(&FakeTree::default(), &[]);

        assert_eq!(graph.elements().count(), 1);
        assert_eq!(graph.relations().count(), 0);
    }

    #[test]
    fn a_file_at_the_top_of_the_tree_stands_in_the_root() {
        let graph = inspected(&FakeTree::holding(&[("README.md", "hi")]), &[]);

        assert!(contains(&graph, ".", "README.md"));
    }

    #[test]
    fn every_directory_a_file_lies_in_stands_under_its_name_on_disk() {
        let graph = inspected(
            &FakeTree::holding(&[("crates/engine/src/lib.rs", ""), ("crates/app/main.rs", "")]),
            &[],
        );

        for (directory, name) in [
            ("crates", "crates"),
            ("crates/engine", "engine"),
            ("crates/engine/src", "src"),
            ("crates/app", "app"),
        ] {
            let element = graph.element(&id(directory)).unwrap();
            assert_eq!(element.kind(), ElementKind::Directory, "{directory}");
            assert_eq!(element.name().as_str(), name);
        }
        assert!(contains(&graph, ".", "crates"));
        assert!(contains(&graph, "crates", "crates/engine"));
        assert!(contains(&graph, "crates", "crates/app"));
        assert!(contains(&graph, "crates/engine", "crates/engine/src"));
        assert!(contains(
            &graph,
            "crates/engine/src",
            "crates/engine/src/lib.rs"
        ));
        assert!(contains(&graph, "crates/app", "crates/app/main.rs"));
        assert_eq!(graph.elements().count(), 7);
    }

    #[test]
    fn a_file_stands_under_its_name_with_the_fingerprint_of_its_contents() {
        let graph = inspected(&FakeTree::holding(&[("docs/guide.md", "hello")]), &[]);

        let file = graph.element(&id("docs/guide.md")).unwrap();
        assert_eq!(file.kind(), ElementKind::File);
        assert_eq!(file.name().as_str(), "guide.md");
        assert_eq!(file.fingerprint(), Some(Fingerprint::of(b"hello")));
    }

    #[test]
    fn a_directory_holding_one_directory_still_stands_as_itself() {
        let graph = inspected(&FakeTree::holding(&[("a/b/c.txt", "")]), &[]);

        assert!(contains(&graph, ".", "a"));
        assert!(contains(&graph, "a", "a/b"));
        assert!(contains(&graph, "a/b", "a/b/c.txt"));
    }

    #[test]
    fn a_file_and_a_directory_of_one_stem_are_two_elements() {
        let graph = inspected(
            &FakeTree::holding(&[("src/physics.rs", ""), ("src/physics/body.rs", "")]),
            &[],
        );

        assert_eq!(
            graph.element(&id("src/physics.rs")).unwrap().kind(),
            ElementKind::File
        );
        assert_eq!(
            graph.element(&id("src/physics")).unwrap().kind(),
            ElementKind::Directory
        );
        assert!(contains(&graph, "src", "src/physics.rs"));
        assert!(contains(&graph, "src", "src/physics"));
        assert!(contains(&graph, "src/physics", "src/physics/body.rs"));
    }

    #[test]
    fn a_mark_marks_its_directory_and_changes_nothing_else_about_it() {
        let tree = FakeTree::holding(&[("engine/Cargo.toml", ""), ("engine/lib.rs", "")]);
        let rust = FakeAnalyzer::named("Rust").marking("engine", "acme-engine");
        let unmarked = inspected(&tree, &[]);
        let graph = inspected(&tree, &[&rust]);

        let engine = graph.element(&id("engine")).unwrap();
        assert_eq!(
            engine.marks(),
            &BTreeSet::from([mark("Rust", "acme-engine")])
        );
        assert_eq!(engine.name().as_str(), "engine");
        assert_eq!(
            graph.relations().collect::<Vec<_>>(),
            unmarked.relations().collect::<Vec<_>>()
        );
        assert_eq!(graph.elements().count(), unmarked.elements().count());
    }

    #[test]
    fn a_mark_on_the_root_marks_the_root() {
        let tree = FakeTree::holding(&[("go.mod", "")]);
        let go = FakeAnalyzer::named("Go").marking("", "example.com/acme");
        let graph = inspected(&tree, &[&go]);

        assert_eq!(
            graph.element(&ElementId::root()).unwrap().marks(),
            &BTreeSet::from([mark("Go", "example.com/acme")])
        );
    }

    #[test]
    fn two_marks_on_one_directory_both_stand() {
        let tree = FakeTree::holding(&[("web/package.json", ""), ("web/Cargo.toml", "")]);
        let rust = FakeAnalyzer::named("Rust")
            .marking("web", "acme-web")
            .marking("web", "acme-web-macros");
        let typescript = FakeAnalyzer::named("TypeScript").marking("web", "@acme/web");
        let graph = inspected(&tree, &[&rust, &typescript]);

        assert_eq!(
            graph.element(&id("web")).unwrap().marks(),
            &BTreeSet::from([
                mark("Rust", "acme-web"),
                mark("Rust", "acme-web-macros"),
                mark("TypeScript", "@acme/web"),
            ])
        );
    }

    #[test]
    fn a_declaration_stands_in_its_file() {
        let tree = FakeTree::holding(&[("src/lib.rs", "")]);
        let rust = FakeAnalyzer::named("Rust").declaring(function("src/lib.rs", "run"));
        let graph = inspected(&tree, &[&rust]);

        let run = graph.element(&id("src/lib.rs#function:run")).unwrap();
        assert_eq!(run.kind(), ElementKind::Function);
        assert_eq!(run.name().as_str(), "run");
        assert!(contains(&graph, "src/lib.rs", "src/lib.rs#function:run"));
    }

    #[test]
    fn a_nested_declaration_stands_inside_the_declaration_it_is_written_in() {
        let tree = FakeTree::holding(&[("src/config.rs", "")]);
        let rust = FakeAnalyzer::named("Rust")
            .declaring(written_inside(
                function("src/config.rs", "Config::new"),
                DeclarationKind::Type,
                "Config",
            ))
            .declaring(Declaration {
                kind: DeclarationKind::Type,
                ..function("src/config.rs", "Config")
            });
        let graph = inspected(&tree, &[&rust]);

        assert!(contains(
            &graph,
            "src/config.rs#type:Config",
            "src/config.rs#function:Config::new"
        ));
        assert!(!contains(
            &graph,
            "src/config.rs",
            "src/config.rs#function:Config::new"
        ));
        assert_eq!(
            graph
                .element(&id("src/config.rs#function:Config::new"))
                .unwrap()
                .name()
                .as_str(),
            "Config::new"
        );
    }

    #[test]
    fn an_import_is_recorded_between_the_places_it_names() {
        let tree = FakeTree::holding(&[("app/main.go", ""), ("lib/util.go", "")]);
        let go = FakeAnalyzer::named("Go")
            .declaring(function("app/main.go", "main"))
            .depending(import(
                DependencyStart::Declaration(reference(
                    "app/main.go",
                    DeclarationKind::Function,
                    "main",
                )),
                DependencyEnd::Directory(directory("lib")),
            ));
        let graph = inspected(&tree, &[&go]);

        assert_eq!(
            origins(&graph, "app/main.go#function:main", "lib"),
            BTreeSet::from([origin("Go", DependencyKind::Import)])
        );
    }

    #[test]
    fn a_declared_dependency_runs_from_the_manifest_to_the_marked_directory() {
        let tree = FakeTree::holding(&[("app/Cargo.toml", ""), ("engine/Cargo.toml", "")]);
        let rust = FakeAnalyzer::named("Rust")
            .marking("engine", "acme-engine")
            .depending(Dependency::Declared {
                manifest: path("app/Cargo.toml"),
                to: DeclaredEnd::Package(directory("engine")),
            });
        let graph = inspected(&tree, &[&rust]);

        assert_eq!(
            origins(&graph, "app/Cargo.toml", "engine"),
            BTreeSet::from([origin("Rust", DependencyKind::Declared)])
        );
    }

    #[test]
    fn a_declared_dependency_on_a_file_runs_from_the_manifest_to_that_file() {
        let tree = FakeTree::holding(&[("app/BUILD", ""), ("engine/lib.py", "")]);
        let bazel = FakeAnalyzer::named("Bazel").depending(Dependency::Declared {
            manifest: path("app/BUILD"),
            to: DeclaredEnd::File(path("engine/lib.py")),
        });
        let graph = inspected(&tree, &[&bazel]);

        assert_eq!(
            origins(&graph, "app/BUILD", "engine/lib.py"),
            BTreeSet::from([origin("Bazel", DependencyKind::Declared)])
        );
    }

    #[test]
    fn a_dependency_witnessed_twice_is_one_relation_with_two_origins() {
        let tree = FakeTree::holding(&[("web/index.ts", ""), ("lib/util.ts", "")]);
        let file_on_file = || {
            import(
                DependencyStart::File(path("web/index.ts")),
                DependencyEnd::File(path("lib/util.ts")),
            )
        };
        let typescript = FakeAnalyzer::named("TypeScript").depending(file_on_file());
        let javascript = FakeAnalyzer::named("JavaScript")
            .depending(file_on_file())
            .depending(file_on_file());
        let graph = inspected(&tree, &[&typescript, &javascript]);

        let depends_on = |relation: &&Relation| relation.kind == RelationKind::DependsOn;
        assert_eq!(graph.relations().filter(depends_on).count(), 1);
        assert_eq!(
            origins(&graph, "web/index.ts", "lib/util.ts"),
            BTreeSet::from([
                origin("TypeScript", DependencyKind::Import),
                origin("JavaScript", DependencyKind::Import),
            ])
        );
    }

    #[test]
    fn an_import_and_a_declared_dependency_between_one_pair_are_one_relation() {
        let tree = FakeTree::holding(&[("go.mod", ""), ("lib/go.mod", "")]);
        let go = FakeAnalyzer::named("Go")
            .marking("lib", "example.com/lib")
            .depending(Dependency::Declared {
                manifest: path("go.mod"),
                to: DeclaredEnd::Package(directory("lib")),
            })
            .depending(import(
                DependencyStart::File(path("go.mod")),
                DependencyEnd::Directory(directory("lib")),
            ));
        let graph = inspected(&tree, &[&go]);

        assert_eq!(
            origins(&graph, "go.mod", "lib"),
            BTreeSet::from([
                origin("Go", DependencyKind::Import),
                origin("Go", DependencyKind::Declared),
            ])
        );
    }

    #[test]
    fn every_result_carries_the_name_of_its_analyzer() {
        let tree = FakeTree::holding(&[("engine/Cargo.toml", ""), ("engine/lib.rs", "")]);
        let rust = FakeAnalyzer::named("Rust")
            .marking("engine", "acme-engine")
            .declaring(function("engine/lib.rs", "run"))
            .depending(import(
                DependencyStart::File(path("engine/lib.rs")),
                DependencyEnd::File(path("engine/Cargo.toml")),
            ))
            .missing_out("engine/lib.rs");
        let inspection = inspect(&tree, &[&rust], &Unobserved).unwrap();
        let graph = &inspection.graph;

        let rust = analyzer("Rust");
        assert!(
            graph
                .element(&id("engine"))
                .unwrap()
                .marks()
                .iter()
                .all(|mark| mark.analyzer == rust)
        );
        assert_eq!(
            graph
                .element(&id("engine/lib.rs#function:run"))
                .unwrap()
                .analyzer(),
            Some(&rust)
        );
        assert!(
            origins(graph, "engine/lib.rs", "engine/Cargo.toml")
                .iter()
                .all(|origin| origin.analyzer == rust)
        );
        assert_eq!(inspection.gaps.len(), 1);
        assert_eq!(inspection.gaps[0].analyzer, rust);
    }

    #[test]
    fn what_an_analyzer_could_not_read_comes_out_beside_the_graph_and_still_stands_in_it() {
        let tree = FakeTree::holding(&[("a/x", "")]);
        let one = FakeAnalyzer::named("One").missing_out("a/x");
        let two = FakeAnalyzer::named("Two");
        let inspection = inspect(&tree, &[&one, &two], &Unobserved).unwrap();

        assert_eq!(
            inspection.gaps,
            vec![DeclaredGap {
                analyzer: analyzer("One"),
                path: path("a/x"),
                reason: GapReason::NonUtf8Text,
            }]
        );
        assert_eq!(
            inspection.gaps[0].to_string(),
            format!("a/x: {}", GapReason::NonUtf8Text)
        );
        assert!(
            inspection.graph.element(&id("a/x")).is_some(),
            "a file an analyzer could not read still stands in the picture"
        );
    }

    #[test]
    fn a_mark_on_a_directory_the_tree_does_not_hold_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").marking("crates/gone", "gone");

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("crates/a/x", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::MarkedDirectory(directory("crates/gone"))
            )
        );
    }

    #[test]
    fn a_mark_on_a_file_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").marking("Cargo.toml", "acme");

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("Cargo.toml", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::MarkedDirectory(directory("Cargo.toml"))
            )
        );
    }

    #[test]
    fn a_declaration_in_a_file_the_tree_does_not_hold_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").declaring(function("src/gone.rs", "run"));

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("src/lib.rs", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::DeclaringFile(path("src/gone.rs"))
            )
        );
    }

    #[test]
    fn a_declaration_inside_a_declaration_nobody_read_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").declaring(written_inside(
            function("src/lib.rs", "Config::new"),
            DeclarationKind::Type,
            "Config",
        ));

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("src/lib.rs", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::EnclosingDeclaration(reference(
                    "src/lib.rs",
                    DeclarationKind::Type,
                    "Config"
                ))
            )
        );
    }

    #[test]
    fn a_declaration_written_inside_itself_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust")
            .declaring(written_inside(
                function("src/lib.rs", "a"),
                DeclarationKind::Function,
                "b",
            ))
            .declaring(written_inside(
                function("src/lib.rs", "b"),
                DeclarationKind::Function,
                "a",
            ));

        assert!(matches!(
            inspect(&FakeTree::holding(&[("src/lib.rs", "")]), &[&rust], &Unobserved),
            Err(InspectionError::InsideItself { analyzer, .. }) if analyzer.as_str() == "Rust"
        ));
    }

    #[test]
    fn a_dependency_from_something_the_tree_does_not_hold_fails_the_inspection() {
        let start = DependencyStart::Declaration(reference(
            "src/lib.rs",
            DeclarationKind::Function,
            "unread",
        ));
        let rust = FakeAnalyzer::named("Rust").depending(import(
            start.clone(),
            DependencyEnd::File(path("src/lib.rs")),
        ));

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("src/lib.rs", "")]),
                &[&rust],
                &Unobserved
            )),
            (analyzer("Rust"), Missing::DependencyStart(start))
        );
    }

    #[test]
    fn a_dependency_on_something_the_tree_does_not_hold_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").depending(Dependency::Declared {
            manifest: path("Cargo.toml"),
            to: DeclaredEnd::Package(directory("crates/gone")),
        });

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("Cargo.toml", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::DependencyEnd(DependencyEnd::Directory(directory("crates/gone")))
            )
        );
    }

    #[test]
    fn a_dependency_on_a_directory_named_as_a_file_fails_the_inspection() {
        let rust = FakeAnalyzer::named("Rust").depending(import(
            DependencyStart::File(path("src/lib.rs")),
            DependencyEnd::File(path("src")),
        ));

        assert_eq!(
            missing(inspect(
                &FakeTree::holding(&[("src/lib.rs", "")]),
                &[&rust],
                &Unobserved
            )),
            (
                analyzer("Rust"),
                Missing::DependencyEnd(DependencyEnd::File(path("src")))
            )
        );
    }

    #[test]
    fn two_declarations_of_one_file_kind_and_name_fail_the_inspection() {
        let tree = FakeTree::holding(&[("src/lib.rs", "")]);
        let one = FakeAnalyzer::named("One").declaring(function("src/lib.rs", "run"));
        let two = FakeAnalyzer::named("Two").declaring(function("src/lib.rs", "run"));

        assert!(matches!(
            inspect(&tree, &[&one, &two], &Unobserved),
            Err(InspectionError::Inconsistent { .. })
        ));
    }

    #[test]
    fn a_failure_on_a_missing_place_says_which_analyzer_named_what() {
        let error = InspectionError::Missing {
            analyzer: analyzer("Rust"),
            missing: Missing::MarkedDirectory(directory("crates/gone")),
        };

        assert_eq!(
            error.to_string(),
            "the Rust analyzer marks the directory crates/gone, which the sources do not hold"
        );
    }

    /// Reads every file ending in `.src`. A file names a function in its
    /// contents, and contents ending in `!` also declare a gap at the file;
    /// contents starting with `slow ` take a while to read and to witness.
    /// The index holds the first file of each name in file order, and a
    /// file's witness is the first file holding its name. Resolving pairs
    /// each reading with the witness at its position: a file that is its own
    /// first declares the function, any other declares a gap naming the
    /// first. So the order of the readings and of the witnesses shows in the
    /// graph and in the gaps.
    struct FirstOfEachName;

    struct Named {
        file: SourcePath,
        name: String,
        slow: bool,
    }

    fn take_a_while(slow: bool) {
        if slow {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    impl SourceAnalyzer for FirstOfEachName {
        type Survey = ();
        type Reading = Named;
        type Index = BTreeMap<String, SourcePath>;
        type Witness = SourcePath;

        fn name(&self) -> AnalyzerName {
            analyzer("FirstOfEachName")
        }

        fn survey(&self, _files: &[SourceFile]) -> Surveyed<()> {
            Surveyed {
                survey: (),
                gaps: Vec::new(),
            }
        }

        fn reads(&self, (): &(), path: &SourcePath) -> bool {
            path.extension() == Some("src")
        }

        fn read(&self, (): &(), file: &SourceFile) -> FileReading<Named> {
            let contents = std::str::from_utf8(&file.contents).unwrap();
            let (contents, slow) = match contents.strip_prefix("slow ") {
                Some(rest) => (rest, true),
                None => (contents, false),
            };
            take_a_while(slow);
            let (name, gaps) = match contents.strip_suffix('!') {
                Some(name) => (
                    name,
                    vec![AnalysisGap {
                        path: file.path.clone(),
                        reason: GapReason::NonUtf8Text,
                    }],
                ),
                None => (contents, Vec::new()),
            };
            FileReading {
                reading: Named {
                    file: file.path.clone(),
                    name: name.to_owned(),
                    slow,
                },
                gaps,
            }
        }

        fn index(&self, (): &(), readings: &[Named]) -> BTreeMap<String, SourcePath> {
            let mut first = BTreeMap::new();
            for reading in readings {
                first
                    .entry(reading.name.clone())
                    .or_insert_with(|| reading.file.clone());
            }
            first
        }

        fn witness(
            &self,
            (): &(),
            first: &BTreeMap<String, SourcePath>,
            reading: &Named,
        ) -> SourcePath {
            take_a_while(reading.slow);
            first[&reading.name].clone()
        }

        fn resolve(
            &self,
            (): (),
            _first: BTreeMap<String, SourcePath>,
            readings: Vec<Named>,
            witnesses: Vec<SourcePath>,
        ) -> SourceStructure {
            let mut structure = SourceStructure::default();
            for (reading, first) in readings.into_iter().zip(witnesses) {
                if first == reading.file {
                    structure
                        .declarations
                        .push(function(reading.file.as_str(), &reading.name));
                } else {
                    structure.gaps.push(AnalysisGap {
                        path: reading.file,
                        reason: GapReason::ConflictingDefinitions { other: first },
                    });
                }
            }
            structure
        }
    }

    /// Fifty files the first-of-each-name analyzer reads, twenty names among
    /// them, every seventh file with a gap and the first ten slow to read
    /// and to witness, beside one file it does not read.
    fn numbered_sources() -> FakeTree {
        let files: Vec<(String, String)> = (0..50)
            .map(|index| {
                let slow = if index < 10 { "slow " } else { "" };
                let gap = if index % 7 == 0 { "!" } else { "" };
                (
                    format!("src/file{index:02}.src"),
                    format!("{slow}name{}{gap}", index % 20),
                )
            })
            .chain([("README".to_owned(), String::new())])
            .collect();
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, contents)| (path.as_str(), contents.as_str()))
            .collect();
        FakeTree::holding(&borrowed)
    }

    fn workers(count: usize) -> NonZeroUsize {
        NonZeroUsize::new(count).unwrap()
    }

    #[test]
    fn reading_and_witnessing_on_many_workers_yields_what_one_worker_yields() {
        let tree = numbered_sources();
        let silent = FakeAnalyzer::named("Silent").missing_out("README");
        let analyzers: [&dyn AnySourceAnalyzer; 2] = [&FirstOfEachName, &silent];

        let on_one = inspect_on(&tree, &analyzers, workers(1), &Unobserved).unwrap();
        let on_many = inspect_on(&tree, &analyzers, workers(8), &Unobserved).unwrap();

        assert_eq!(
            on_one.gaps.len(),
            8 + 30 + 1,
            "the fixture reads as intended"
        );
        assert_eq!(on_many, on_one);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Heard {
        Step(InspectionStep),
        FileRead,
    }

    #[derive(Default)]
    struct Listener(Mutex<Vec<Heard>>);

    impl ProgressObserver for Listener {
        fn step(&self, step: InspectionStep) {
            self.0.lock().unwrap().push(Heard::Step(step));
        }

        fn file_read(&self) {
            self.0.lock().unwrap().push(Heard::FileRead);
        }
    }

    #[test]
    fn the_observer_hears_each_step_and_as_many_files_read_as_each_analyzer_has_to_read() {
        let silent = FakeAnalyzer::named("Silent");
        let listener = Listener::default();

        inspect(&numbered_sources(), &[&FirstOfEachName, &silent], &listener).unwrap();

        let reading = analyzer("FirstOfEachName");
        let mut expected = vec![
            Heard::Step(InspectionStep::ReadingTree),
            Heard::Step(InspectionStep::Surveying {
                analyzer: reading.clone(),
            }),
            Heard::Step(InspectionStep::Analyzing {
                analyzer: reading,
                files: 50,
            }),
        ];
        expected.extend((0..50).map(|_| Heard::FileRead));
        expected.extend([
            Heard::Step(InspectionStep::Surveying {
                analyzer: analyzer("Silent"),
            }),
            Heard::Step(InspectionStep::Analyzing {
                analyzer: analyzer("Silent"),
                files: 0,
            }),
            Heard::Step(InspectionStep::Assembling),
        ]);
        assert_eq!(listener.0.into_inner().unwrap(), expected);
    }
}
