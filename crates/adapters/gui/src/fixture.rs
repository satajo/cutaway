//! Architectures for tests, written as the model identifies its elements:
//! `.` for the root, a path for a directory or a file, and
//! `<file>#<kind>:<name>` for a declaration.
//!
//! The kind of an element follows from its id: a declaration says its kind,
//! a path whose last segment holds a dot is a file, and every other path is
//! a directory. A directory or a file is named by the last segment of its
//! path, the root by [`ROOT_NAME`], and a declaration by the name its id
//! carries. Every declaration is read by the analyzer [`ANALYZER`], and a
//! dependency written here has no origin, as a plan draws one.
//!
//! Beside them stand [`Nowhere`], the plan store an opened project saves
//! into, and versions of a project to compare, read through an inspector
//! the test holds and lets go.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, mpsc};

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, DeclarationKind, Element, ElementId, ElementName, Relation,
    RelationKind,
};
use cutaway_inspection::Inspection;
use cutaway_inspection::ports::progress::{InspectionStep, ProgressObserver};
use cutaway_inspection::ports::project_history::{Version, VersionId};
use cutaway_planning::Plan;
use cutaway_planning::ports::plan_store::{PlanStore, PlanStoreError};

use crate::{InspectVersionError, VersionInspector};

/// A store that keeps nothing: a session must be able to save its plan
/// somewhere, and what the picture shows does not depend on where.
pub(crate) struct Nowhere;

impl PlanStore for Nowhere {
    fn load(&self) -> Result<Option<Plan>, PlanStoreError> {
        Ok(None)
    }

    fn save(&self, _plan: &Plan) -> Result<(), PlanStoreError> {
        Ok(())
    }
}

/// The name of the analyzer that reads every declaration of a fixture.
pub(crate) const ANALYZER: &str = "Alpha";

/// The name of the root directory, as the repository's directory names it.
pub(crate) const ROOT_NAME: &str = "repository";

pub(crate) fn id(text: &str) -> ElementId {
    ElementId::new(text).unwrap()
}

pub(crate) fn name(text: &str) -> ElementName {
    ElementName::new(text).unwrap()
}

pub(crate) fn analyzer() -> AnalyzerName {
    AnalyzerName::new(ANALYZER).unwrap()
}

/// The element an id names, of the kind the id's form says.
pub(crate) fn element(text: &str) -> Element {
    if let Some((_, declared)) = text.split_once('#') {
        let (tag, declared_name) = declared
            .split_once(':')
            .expect("a declaration id reads <file>#<kind>:<name>");
        let kind = match tag {
            "type" => DeclarationKind::Type,
            "function" => DeclarationKind::Function,
            "module" => DeclarationKind::Module,
            other => panic!("no declaration kind is tagged {other}"),
        };
        return Element::declaration(id(text), name(declared_name), kind, Some(analyzer()));
    }
    if text == "." {
        return Element::directory(ElementId::root(), name(ROOT_NAME), BTreeSet::new());
    }
    let segment = text.rsplit('/').next().unwrap_or(text);
    if segment.contains('.') {
        Element::file(id(text), name(segment), None)
    } else {
        Element::directory(id(text), name(segment), BTreeSet::new())
    }
}

pub(crate) fn add(graph: &mut ArchitectureGraph, text: &str) {
    graph.add_element(element(text)).unwrap();
}

pub(crate) fn contain(graph: &mut ArchitectureGraph, frame: &str, inner: &str) {
    graph
        .add_relation(Relation {
            from: id(frame),
            to: id(inner),
            kind: RelationKind::Contains,
        })
        .unwrap();
}

pub(crate) fn depends(from: &str, to: &str) -> Relation {
    Relation {
        from: id(from),
        to: id(to),
        kind: RelationKind::DependsOn,
    }
}

pub(crate) fn depend(graph: &mut ArchitectureGraph, from: &str, to: &str) {
    graph.add_relation(depends(from, to)).unwrap();
}

/// A graph of the elements the ids name, held and wired as listed.
pub(crate) fn graph_of(
    elements: &[&str],
    contains: &[(&str, &str)],
    dependencies: &[(&str, &str)],
) -> ArchitectureGraph {
    let mut graph = ArchitectureGraph::new();
    for element in elements {
        add(&mut graph, element);
    }
    for (frame, inner) in contains {
        contain(&mut graph, frame, inner);
    }
    for (from, to) in dependencies {
        depend(&mut graph, from, to);
    }
    graph
}

/// The versions listed, newest first, each saying what it did.
pub(crate) fn listed(ids: &[&str]) -> Vec<Version> {
    ids.iter()
        .map(|id| Version {
            id: VersionId::new(*id).unwrap(),
            summary: format!("what {id} did"),
        })
        .collect()
}

/// The version [`version_reading`] cannot read.
pub(crate) const BROKEN: &str = "broken";

/// How one version reads: directories `a` and `b`, the file `a/one.rs` that
/// every version holds, and a file in `b` that only this version holds, so
/// any two versions differ inside `b` and nowhere else. [`BROKEN`] cannot
/// be read.
pub(crate) fn version_reading(version: &VersionId) -> Result<Inspection, InspectVersionError> {
    if version.as_str() == BROKEN {
        return Err(InspectVersionError::Repository {
            source: "the commit cannot be read".into(),
        });
    }
    let own = format!("b/{version}.rs");
    Ok(Inspection {
        graph: graph_of(
            &[".", "a", "b", "a/one.rs", &own],
            &[(".", "a"), (".", "b"), ("a", "a/one.rs"), ("b", &own)],
            &[],
        ),
        gaps: Vec::new(),
    })
}

/// How many times a version inspector was asked for each version.
#[derive(Clone, Default)]
pub(crate) struct Calls(Arc<Mutex<BTreeMap<VersionId, usize>>>);

impl Calls {
    fn count(&self, version: &VersionId) {
        *self.0.lock().unwrap().entry(version.clone()).or_insert(0) += 1;
    }

    /// How many times the inspector was asked for the version.
    pub(crate) fn of(&self, version: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .get(&VersionId::new(version).unwrap())
            .copied()
            .unwrap_or_default()
    }
}

/// A version inspector that reads with `read` at once, counting every
/// version it is asked for.
pub(crate) fn counted_versions(
    read: impl Fn(&VersionId) -> Result<Inspection, InspectVersionError> + Send + Sync + 'static,
) -> (VersionInspector, Calls) {
    let calls = Calls::default();
    let counted = calls.clone();
    let inspector: VersionInspector =
        Box::new(move |id: &VersionId, observer: &dyn ProgressObserver| {
            counted.count(id);
            observer.step(InspectionStep::ReadingTree);
            read(id)
        });
    (inspector, calls)
}

/// The test's hold on a version inspector: the inspector tells the test
/// every version it is asked for, and reads it only once the test lets it
/// go.
pub(crate) struct Gate {
    asked: mpsc::Receiver<VersionId>,
    release: mpsc::Sender<()>,
}

/// A version inspector that reads with `read` once the test lets it go, and
/// the test's hold on it.
pub(crate) fn held_versions(
    read: impl Fn(&VersionId) -> Result<Inspection, InspectVersionError> + Send + Sync + 'static,
) -> (VersionInspector, Gate) {
    let (tell, asked) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let inspector: VersionInspector =
        Box::new(move |id: &VersionId, observer: &dyn ProgressObserver| {
            observer.step(InspectionStep::ReadingTree);
            // A test that has let go of its hold lets every reading go.
            if tell.send(id.clone()).is_ok() {
                let _ = gate.lock().unwrap().recv();
            }
            read(id)
        });
    (inspector, Gate { asked, release })
}

impl Gate {
    /// Waits until the inspector is asked for a version, and answers which,
    /// without letting the reading go.
    pub(crate) fn asked(&self) -> VersionId {
        self.asked
            .recv()
            .expect("the inspector is asked for a version")
    }

    /// Lets the reading asked for go.
    pub(crate) fn release(&self) {
        self.release.send(()).unwrap();
    }

    /// Waits until the inspector is asked for a version, lets the reading
    /// go, and answers which version it was.
    pub(crate) fn answer(&self) -> VersionId {
        let asked = self.asked();
        self.release();
        asked
    }

    /// Lets every reading go until nothing holds the inspector any more:
    /// whatever it was handed to has been dropped, and every reading that
    /// shared it has ended.
    pub(crate) fn outlive(&self) {
        while self.asked.recv().is_ok() {
            self.release();
        }
    }
}
