//! Walking the containment of an architecture.
//!
//! Several planning queries read a graph the same way: an entry names one
//! boundary and means everything the boundary holds. The walk climbs the
//! `Contains` relations from an element outward, so it answers "does this
//! lie inside that" for elements at any depth.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{ArchitectureGraph, ElementId, RelationKind};

/// The containment parent of every contained element of a graph. A walk
/// that climbs the containment of a whole graph asks this once instead of
/// searching the relations per step.
pub(crate) type Parents = BTreeMap<ElementId, ElementId>;

pub(crate) fn containment_parents(base: &ArchitectureGraph) -> Parents {
    base.relations()
        .filter(|relation| relation.kind == RelationKind::Contains)
        .map(|relation| (relation.to.clone(), relation.from.clone()))
        .collect()
}

/// Whether an element is the boundary itself or sits anywhere inside it.
pub(crate) fn lies_within(element: &ElementId, boundary: &ElementId, parents: &Parents) -> bool {
    // Containment is a tree in every graph a lens accepts, but a walk that
    // trusts that and meets a cycle never ends; the seen set bounds it.
    let mut seen = BTreeSet::new();
    let mut current = Some(element);
    while let Some(id) = current {
        if id == boundary {
            return true;
        }
        if !seen.insert(id.clone()) {
            return false;
        }
        current = parents.get(id);
    }
    false
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{DeclarationKind, Element, ElementName, Relation};

    use super::*;

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn name(text: &str) -> ElementName {
        ElementName::new(text).unwrap()
    }

    /// a ⊃ a/lib.rs ⊃ a/lib.rs#type:X, and b beside a.
    fn base() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        for element in [
            Element::directory(id("a"), name("a"), BTreeSet::new()),
            Element::directory(id("b"), name("b"), BTreeSet::new()),
            Element::file(id("a/lib.rs"), name("lib.rs"), None),
            Element::declaration(
                id("a/lib.rs#type:X"),
                name("X"),
                DeclarationKind::Type,
                None,
            ),
        ] {
            graph.add_element(element).unwrap();
        }
        for (from, to) in [("a", "a/lib.rs"), ("a/lib.rs", "a/lib.rs#type:X")] {
            graph
                .add_relation(Relation {
                    from: id(from),
                    to: id(to),
                    kind: RelationKind::Contains,
                })
                .unwrap();
        }
        graph
    }

    #[test]
    fn a_boundary_holds_everything_below_it_however_deep() {
        let parents = containment_parents(&base());
        assert!(lies_within(&id("a/lib.rs#type:X"), &id("a"), &parents));
        assert!(lies_within(&id("a/lib.rs"), &id("a"), &parents));
    }

    #[test]
    fn a_boundary_holds_itself() {
        let parents = containment_parents(&base());
        assert!(lies_within(&id("a"), &id("a"), &parents));
    }

    #[test]
    fn a_boundary_holds_nothing_beside_it() {
        let parents = containment_parents(&base());
        assert!(!lies_within(&id("b"), &id("a"), &parents));
        assert!(!lies_within(&id("a"), &id("a/lib.rs"), &parents));
    }
}
