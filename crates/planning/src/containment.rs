//! Whether one element of an architecture lies inside another.
//!
//! Several planning queries read a graph the same way: an entry names one
//! boundary and means everything the boundary holds, at any depth.

use cutaway_architecture::{ArchitectureGraph, ElementId};

/// Whether an element is the boundary itself or sits anywhere inside it.
pub(crate) fn lies_within(
    element: &ElementId,
    boundary: &ElementId,
    base: &ArchitectureGraph,
) -> bool {
    element == boundary
        || base
            .ancestors_of(element)
            .any(|container| container == boundary)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use cutaway_architecture::{DeclarationKind, Element, ElementName, Relation, RelationKind};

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
        let base = base();
        assert!(lies_within(&id("a/lib.rs#type:X"), &id("a"), &base));
        assert!(lies_within(&id("a/lib.rs"), &id("a"), &base));
    }

    #[test]
    fn a_boundary_holds_itself() {
        let base = base();
        assert!(lies_within(&id("a"), &id("a"), &base));
    }

    #[test]
    fn a_boundary_holds_nothing_beside_it() {
        let base = base();
        assert!(!lies_within(&id("b"), &id("a"), &base));
        assert!(!lies_within(&id("a"), &id("a/lib.rs"), &base));
    }
}
