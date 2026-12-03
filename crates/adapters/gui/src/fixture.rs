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
//! Beside them stands [`Nowhere`], the plan store an opened project saves
//! into.

use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, DeclarationKind, Element, ElementId, ElementName, Relation,
    RelationKind,
};
use cutaway_planning::Plan;
use cutaway_planning::ports::plan_store::{PlanStore, PlanStoreError};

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
