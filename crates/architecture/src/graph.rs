use std::collections::{BTreeMap, BTreeSet};

use crate::element::{Element, ElementId};
use crate::relation::{DependencyOrigin, Relation, RelationKind};

/// The architecture of one version of a software project.
///
/// Invariants, enforced on every mutation:
/// - Element ids are unique.
/// - Every relation is unique and both of its endpoints exist in the graph.
/// - Origins belong to `DependsOn` relations the graph holds, and leave with
///   them.
/// - Containment is a forest: an element has at most one container, and no
///   element contains itself at any depth.
/// - `containers` and `contents` index exactly the `Contains` relations the
///   graph holds, so graphs holding equal relations hold equal indexes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchitectureGraph {
    elements: BTreeMap<ElementId, Element>,
    relations: BTreeSet<Relation>,
    origins: BTreeMap<Relation, BTreeSet<DependencyOrigin>>,
    containers: BTreeMap<ElementId, ElementId>,
    /// Holds no empty set: an element without contents has no entry.
    contents: BTreeMap<ElementId, BTreeSet<ElementId>>,
}

static NO_ORIGINS: BTreeSet<DependencyOrigin> = BTreeSet::new();

impl ArchitectureGraph {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_element(&mut self, element: Element) -> Result<(), GraphError> {
        if self.elements.contains_key(&element.id) {
            return Err(GraphError::DuplicateElement { id: element.id });
        }
        self.elements.insert(element.id.clone(), element);
        Ok(())
    }

    /// Fails while any relation still refers to the element: the caller must
    /// retract those relations first, which keeps removals explicit instead
    /// of silently cascading.
    pub fn remove_element(&mut self, id: &ElementId) -> Result<Element, GraphError> {
        if !self.elements.contains_key(id) {
            return Err(GraphError::UnknownElement { id: id.clone() });
        }
        if self.relations.iter().any(|r| &r.from == id || &r.to == id) {
            return Err(GraphError::ElementInUse { id: id.clone() });
        }
        Ok(self
            .elements
            .remove(id)
            .expect("presence was checked above"))
    }

    /// Adds a relation nobody witnessed: a dependency added here has no
    /// origins until one is recorded for it. A containment fails where it
    /// would give its target a second container or place an element inside
    /// itself.
    pub fn add_relation(&mut self, relation: Relation) -> Result<(), GraphError> {
        self.require_endpoints(&relation)?;
        if self.relations.contains(&relation) {
            return Err(GraphError::DuplicateRelation { relation });
        }
        if relation.kind == RelationKind::Contains {
            if let Some(container) = self.containers.get(&relation.to) {
                return Err(GraphError::AlreadyContained {
                    container: container.clone(),
                    relation,
                });
            }
            let closes_cycle = relation.from == relation.to
                || self
                    .ancestors_of(&relation.from)
                    .any(|ancestor| ancestor == &relation.to);
            if closes_cycle {
                return Err(GraphError::CyclicContainment { relation });
            }
            self.containers
                .insert(relation.to.clone(), relation.from.clone());
            self.contents
                .entry(relation.from.clone())
                .or_default()
                .insert(relation.to.clone());
        }
        self.relations.insert(relation);
        Ok(())
    }

    /// Records that `origin` witnessed a dependency of `from` on `to`. The
    /// dependency is one relation however many origins witness it: the
    /// first record adds it, and every record adds its origin to the
    /// dependency's origins, where an origin recorded twice stands once.
    pub fn record_dependency(
        &mut self,
        from: ElementId,
        to: ElementId,
        origin: DependencyOrigin,
    ) -> Result<(), GraphError> {
        let relation = Relation {
            from,
            to,
            kind: RelationKind::DependsOn,
        };
        self.require_endpoints(&relation)?;
        self.relations.insert(relation.clone());
        self.origins.entry(relation).or_default().insert(origin);
        Ok(())
    }

    /// Drops the relation together with its origins.
    pub fn remove_relation(&mut self, relation: &Relation) -> Result<(), GraphError> {
        if self.relations.remove(relation) {
            self.origins.remove(relation);
            if relation.kind == RelationKind::Contains {
                self.containers.remove(&relation.to);
                if let Some(contents) = self.contents.get_mut(&relation.from) {
                    contents.remove(&relation.to);
                    if contents.is_empty() {
                        self.contents.remove(&relation.from);
                    }
                }
            }
            Ok(())
        } else {
            Err(GraphError::UnknownRelation {
                relation: relation.clone(),
            })
        }
    }

    #[must_use]
    pub fn element(&self, id: &ElementId) -> Option<&Element> {
        self.elements.get(id)
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.elements.values()
    }

    pub fn relations(&self) -> impl Iterator<Item = &Relation> {
        self.relations.iter()
    }

    #[must_use]
    pub fn holds(&self, relation: &Relation) -> bool {
        self.relations.contains(relation)
    }

    /// The element that contains `id`; none for an element nothing contains
    /// and for an element the graph does not hold.
    #[must_use]
    pub fn container_of(&self, id: &ElementId) -> Option<&ElementId> {
        self.containers.get(id)
    }

    /// The elements `id` contains, in id order.
    pub fn contents_of(&self, id: &ElementId) -> impl Iterator<Item = &ElementId> {
        self.contents.get(id).into_iter().flatten()
    }

    /// The containers of `id`, nearest first, up to the one nothing contains.
    /// `id` itself is not among them.
    pub fn ancestors_of<'a>(&'a self, id: &ElementId) -> impl Iterator<Item = &'a ElementId> {
        std::iter::successors(self.container_of(id), |container| {
            self.container_of(container)
        })
    }

    /// Who witnessed the relation; empty for a containment, for a relation
    /// the graph does not hold, and for a dependency nobody witnessed.
    #[must_use]
    pub fn origins(&self, relation: &Relation) -> &BTreeSet<DependencyOrigin> {
        self.origins.get(relation).unwrap_or(&NO_ORIGINS)
    }

    fn require_endpoints(&self, relation: &Relation) -> Result<(), GraphError> {
        for endpoint in [&relation.from, &relation.to] {
            if !self.elements.contains_key(endpoint) {
                return Err(GraphError::UnknownElement {
                    id: endpoint.clone(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("element {id} is already in the graph")]
    DuplicateElement { id: ElementId },
    #[error("element {id} is not in the graph")]
    UnknownElement { id: ElementId },
    #[error("element {id} still has relations attached")]
    ElementInUse { id: ElementId },
    #[error("relation \"{relation}\" is already in the graph")]
    DuplicateRelation { relation: Relation },
    #[error("relation \"{relation}\" is not in the graph")]
    UnknownRelation { relation: Relation },
    #[error("relation \"{relation}\" gives {} a second container: {container} already contains it", .relation.to)]
    AlreadyContained {
        relation: Relation,
        container: ElementId,
    },
    #[error("relation \"{relation}\" places an element inside itself")]
    CyclicContainment { relation: Relation },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::AnalyzerName;
    use crate::element::ElementName;
    use crate::relation::DependencyKind;

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn element(text: &str) -> Element {
        Element::file(id(text), ElementName::new(text).unwrap(), None)
    }

    fn relation(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::Contains,
        }
    }

    fn dependency(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::DependsOn,
        }
    }

    fn origin(analyzer: &str, kind: DependencyKind) -> DependencyOrigin {
        DependencyOrigin {
            analyzer: AnalyzerName::new(analyzer).unwrap(),
            kind,
        }
    }

    fn graph_of(ids: &[&str]) -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        for text in ids {
            graph.add_element(element(text)).unwrap();
        }
        graph
    }

    #[test]
    fn every_element_id_is_unique_within_a_graph() {
        let mut graph = graph_of(&["a"]);
        assert_eq!(
            graph.add_element(element("a")),
            Err(GraphError::DuplicateElement { id: id("a") })
        );
    }

    #[test]
    fn a_relation_requires_both_of_its_endpoints_to_exist() {
        let mut graph = graph_of(&["a"]);
        assert_eq!(
            graph.add_relation(relation("a", "missing")),
            Err(GraphError::UnknownElement { id: id("missing") })
        );
    }

    #[test]
    fn the_same_relation_cannot_be_added_twice() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        assert_eq!(
            graph.add_relation(relation("a", "b")),
            Err(GraphError::DuplicateRelation {
                relation: relation("a", "b")
            })
        );
    }

    #[test]
    fn a_graph_holds_exactly_the_relations_added_and_not_retracted() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        graph.add_relation(dependency("b", "a")).unwrap();
        graph.remove_relation(&dependency("b", "a")).unwrap();

        assert!(graph.holds(&relation("a", "b")));
        assert!(!graph.holds(&dependency("a", "b")));
        assert!(!graph.holds(&relation("b", "a")));
        assert!(!graph.holds(&dependency("b", "a")));
    }

    #[test]
    fn an_element_with_relations_attached_cannot_be_removed() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        assert_eq!(
            graph.remove_element(&id("b")),
            Err(GraphError::ElementInUse { id: id("b") })
        );
    }

    #[test]
    fn an_element_can_be_removed_after_its_relations_are_retracted() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        graph.remove_relation(&relation("a", "b")).unwrap();
        let removed = graph.remove_element(&id("b")).unwrap();
        assert_eq!(removed, element("b"));
    }

    #[test]
    fn a_dependency_witnessed_twice_is_one_relation_with_two_origins() {
        let mut graph = graph_of(&["a", "b"]);
        let import = origin("Rust", DependencyKind::Import);
        let declared = origin("Rust", DependencyKind::Declared);

        graph
            .record_dependency(id("a"), id("b"), import.clone())
            .unwrap();
        graph
            .record_dependency(id("a"), id("b"), declared.clone())
            .unwrap();

        assert_eq!(
            graph.relations().collect::<Vec<_>>(),
            vec![&dependency("a", "b")]
        );
        assert_eq!(
            graph.origins(&dependency("a", "b")),
            &BTreeSet::from([import, declared])
        );
    }

    #[test]
    fn an_origin_recorded_twice_stands_once() {
        let mut graph = graph_of(&["a", "b"]);
        let import = origin("Go", DependencyKind::Import);

        graph
            .record_dependency(id("a"), id("b"), import.clone())
            .unwrap();
        assert_eq!(
            graph.record_dependency(id("a"), id("b"), import.clone()),
            Ok(())
        );

        assert_eq!(
            graph.origins(&dependency("a", "b")),
            &BTreeSet::from([import])
        );
    }

    #[test]
    fn recording_a_dependency_requires_both_of_its_endpoints_to_exist() {
        let mut graph = graph_of(&["a"]);
        assert_eq!(
            graph.record_dependency(
                id("a"),
                id("missing"),
                origin("Rust", DependencyKind::Import)
            ),
            Err(GraphError::UnknownElement { id: id("missing") })
        );
        assert_eq!(graph.relations().count(), 0);
    }

    #[test]
    fn a_dependency_added_without_a_witness_has_no_origins() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(dependency("a", "b")).unwrap();
        assert!(graph.origins(&dependency("a", "b")).is_empty());
    }

    #[test]
    fn a_containment_and_an_unknown_relation_have_no_origins() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        assert!(graph.origins(&relation("a", "b")).is_empty());
        assert!(graph.origins(&dependency("b", "a")).is_empty());
    }

    #[test]
    fn a_witness_can_be_recorded_for_a_dependency_added_without_one() {
        let mut graph = graph_of(&["a", "b"]);
        let import = origin("Rust", DependencyKind::Import);
        graph.add_relation(dependency("a", "b")).unwrap();

        graph
            .record_dependency(id("a"), id("b"), import.clone())
            .unwrap();

        assert_eq!(
            graph.origins(&dependency("a", "b")),
            &BTreeSet::from([import])
        );
    }

    #[test]
    fn a_witnessed_dependency_cannot_be_added_again() {
        let mut graph = graph_of(&["a", "b"]);
        graph
            .record_dependency(id("a"), id("b"), origin("Rust", DependencyKind::Import))
            .unwrap();
        assert_eq!(
            graph.add_relation(dependency("a", "b")),
            Err(GraphError::DuplicateRelation {
                relation: dependency("a", "b")
            })
        );
    }

    #[test]
    fn removing_a_dependency_removes_its_origins_with_it() {
        let mut graph = graph_of(&["a", "b"]);
        graph
            .record_dependency(id("a"), id("b"), origin("Rust", DependencyKind::Import))
            .unwrap();

        graph.remove_relation(&dependency("a", "b")).unwrap();
        graph.add_relation(dependency("a", "b")).unwrap();

        assert!(graph.origins(&dependency("a", "b")).is_empty());
        assert_eq!(graph, {
            let mut unwitnessed = graph_of(&["a", "b"]);
            unwitnessed.add_relation(dependency("a", "b")).unwrap();
            unwitnessed
        });
    }

    #[test]
    fn an_element_has_at_most_one_container() {
        let mut graph = graph_of(&["a", "b", "c"]);
        graph.add_relation(relation("a", "c")).unwrap();
        assert_eq!(
            graph.add_relation(relation("b", "c")),
            Err(GraphError::AlreadyContained {
                relation: relation("b", "c"),
                container: id("a"),
            })
        );
        assert_eq!(graph.container_of(&id("c")), Some(&id("a")));
        assert!(!graph.holds(&relation("b", "c")));
    }

    #[test]
    fn an_element_cannot_contain_itself() {
        let mut graph = graph_of(&["a"]);
        assert_eq!(
            graph.add_relation(relation("a", "a")),
            Err(GraphError::CyclicContainment {
                relation: relation("a", "a")
            })
        );
        assert_eq!(graph.relations().count(), 0);
    }

    #[test]
    fn an_element_cannot_contain_one_of_its_containers() {
        let mut graph = graph_of(&["a", "b", "c"]);
        graph.add_relation(relation("a", "b")).unwrap();
        graph.add_relation(relation("b", "c")).unwrap();
        assert_eq!(
            graph.add_relation(relation("c", "a")),
            Err(GraphError::CyclicContainment {
                relation: relation("c", "a")
            })
        );
        assert_eq!(graph.container_of(&id("a")), None);
    }

    #[test]
    fn a_dependency_may_run_against_containment() {
        let mut graph = graph_of(&["a", "b"]);
        graph.add_relation(relation("a", "b")).unwrap();
        graph.add_relation(dependency("b", "a")).unwrap();
        graph.add_relation(dependency("a", "a")).unwrap();
        assert_eq!(graph.container_of(&id("a")), None);
    }

    #[test]
    fn removing_a_containment_frees_the_element_to_be_contained_elsewhere() {
        let mut graph = graph_of(&["a", "b", "c"]);
        graph.add_relation(relation("a", "c")).unwrap();
        graph.remove_relation(&relation("a", "c")).unwrap();

        assert_eq!(graph.container_of(&id("c")), None);
        graph.add_relation(relation("b", "c")).unwrap();
        assert_eq!(graph.container_of(&id("c")), Some(&id("b")));
        assert_eq!(graph.contents_of(&id("a")).count(), 0);
    }

    #[test]
    fn graphs_holding_the_same_relations_are_equal_however_they_got_there() {
        let mut moved = graph_of(&["a", "b", "c"]);
        moved.add_relation(relation("a", "c")).unwrap();
        moved.remove_relation(&relation("a", "c")).unwrap();
        moved.add_relation(relation("b", "c")).unwrap();

        let mut placed = graph_of(&["a", "b", "c"]);
        placed.add_relation(relation("b", "c")).unwrap();

        assert_eq!(moved, placed);
    }

    #[test]
    fn contents_come_back_in_id_order() {
        let mut graph = graph_of(&["root", "c", "a", "b"]);
        graph.add_relation(relation("root", "c")).unwrap();
        graph.add_relation(relation("root", "a")).unwrap();
        graph.add_relation(relation("root", "b")).unwrap();
        assert_eq!(
            graph.contents_of(&id("root")).collect::<Vec<_>>(),
            vec![&id("a"), &id("b"), &id("c")]
        );
        assert_eq!(graph.contents_of(&id("a")).count(), 0);
    }

    #[test]
    fn ancestors_climb_nearest_first_up_to_the_root() {
        let mut graph = graph_of(&["root", "mid", "leaf"]);
        graph.add_relation(relation("root", "mid")).unwrap();
        graph.add_relation(relation("mid", "leaf")).unwrap();
        assert_eq!(
            graph.ancestors_of(&id("leaf")).collect::<Vec<_>>(),
            vec![&id("mid"), &id("root")]
        );
        assert_eq!(graph.ancestors_of(&id("root")).count(), 0);
    }

    #[test]
    fn graphs_whose_dependencies_differ_only_in_their_origins_differ() {
        let mut imported = graph_of(&["a", "b"]);
        imported
            .record_dependency(id("a"), id("b"), origin("Rust", DependencyKind::Import))
            .unwrap();
        let mut declared = graph_of(&["a", "b"]);
        declared
            .record_dependency(id("a"), id("b"), origin("Rust", DependencyKind::Declared))
            .unwrap();

        assert_ne!(imported, declared);
    }
}
