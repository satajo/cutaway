//! What a change of the picture's cut carries across.
//!
//! A new cut is a new picture, not a new question. The reader who studies
//! one boundary closed studies the same boundary open; it merely appears as
//! another box, and the connection between two boundaries appears under
//! another name. Element ids hold across cuts by construction, and a
//! rolled-up connection remembers the concrete relations behind it, so both
//! subjects can be followed from one cut into the next.
//!
//! This module answers where a selection reappears. Every answer is a pure
//! function of the two views and the full graph; the shell only applies
//! them.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{ArchitectureGraph, ElementId, Relation};
use cutaway_lenses::BoundaryView;

use crate::Selection;

/// What became of one selection: where it reappears, and what it lost on the
/// way.
pub(crate) struct Carried {
    pub(crate) selection: Selection,
    /// Set only where a rolled-up connection split: the new picture draws
    /// the concrete dependencies behind the old one as several connections,
    /// and the selection follows the largest of them alone.
    pub(crate) piece: Option<Piece>,
}

/// How much of a split connection came along.
pub(crate) struct Piece {
    /// The concrete dependencies the new connection stands for.
    pub(crate) carried: usize,
    /// The concrete dependencies the old one stood for.
    pub(crate) whole: usize,
}

/// Where one selection made in `before` reappears in `after`. None when the
/// new picture holds nothing the selection could stand for.
pub(crate) fn translated(
    graph: &ArchitectureGraph,
    before: &BoundaryView,
    after: &BoundaryView,
    selection: &Selection,
) -> Option<Carried> {
    match selection {
        Selection::Node(id) => node_in(graph, after, id).map(|id| Carried {
            selection: Selection::Node(id),
            piece: None,
        }),
        Selection::Edge(relation) => edge_in(graph, before, after, relation),
    }
}

/// Where a selected boundary reappears. The rules, in order:
///
/// - A boundary the new picture holds answers as itself.
/// - A folded-away directory answers as the folded box standing for it.
/// - A boundary the new picture hides answers as the nearest boundary above
///   it, which is where its content rolled up to.
/// - A boundary no rendered boundary holds answers nothing.
fn node_in(graph: &ArchitectureGraph, after: &BoundaryView, id: &ElementId) -> Option<ElementId> {
    after.box_showing(graph, id)
}

/// Where a selected connection reappears.
///
/// A rolled-up connection is named by the boundaries it joins, and those
/// change with the cut; the concrete dependencies behind it do not. The
/// connection therefore answers as the connection of the new picture
/// standing for most of the same concrete dependencies.
///
/// A connection with nothing concrete behind it is a planned one, and it
/// answers as itself wherever the new picture still holds both of its ends.
/// Where neither answers - a connection the new picture rolls into a
/// boundary's inside - the boundary it departs answers, so the reader keeps
/// a subject rather than an empty panel.
fn edge_in(
    graph: &ArchitectureGraph,
    before: &BoundaryView,
    after: &BoundaryView,
    relation: &Relation,
) -> Option<Carried> {
    let carried = match before.provenance.get(relation) {
        Some(concrete) => most_alike(&after.provenance, concrete).map(|(edge, shared)| Carried {
            selection: Selection::Edge(edge.clone()),
            // A connection that came along whole says nothing; only a
            // reader following one piece of it needs telling.
            piece: (shared < concrete.len()).then_some(Piece {
                carried: shared,
                whole: concrete.len(),
            }),
        }),
        None => (holds(after, &relation.from) && holds(after, &relation.to)).then(|| Carried {
            selection: Selection::Edge(relation.clone()),
            piece: None,
        }),
    };
    carried.or_else(|| {
        node_in(graph, after, &relation.from).map(|id| Carried {
            selection: Selection::Node(id),
            piece: None,
        })
    })
}

fn holds(view: &BoundaryView, id: &ElementId) -> bool {
    view.graph.element(id).is_some()
}

/// The connection standing for most of the given concrete dependencies and
/// how many of them it stands for, and None while no connection stands for
/// any of them. Ties go to the heavier connection - the one answering for
/// more altogether - and an even tie to the first in id order, so one graph
/// always answers the same way.
fn most_alike<'a>(
    candidates: &'a BTreeMap<Relation, BTreeSet<Relation>>,
    concrete: &BTreeSet<Relation>,
) -> Option<(&'a Relation, usize)> {
    candidates
        .iter()
        .filter_map(|(edge, behind)| {
            let shared = behind.intersection(concrete).count();
            (shared > 0).then_some((shared, behind.len(), edge))
        })
        .max_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                // The first in id order wins, so it must compare greatest.
                .then_with(|| right.2.cmp(left.2))
        })
        .map(|(shared, _, edge)| (edge, shared))
}

#[cfg(test)]
mod tests {
    use cutaway_lenses::{Cut, ResultKind, Switch, boundary_view};

    use super::*;
    use crate::fixture::{analyzer, depends, graph_of, id};

    /// The root ⊃ {a ⊃ {a/one.rs ⊃ the type X, a/two.rs}, b ⊃ b/one.rs,
    /// c ⊃ {c/one ⊃ {c/one/inner.rs, c/one/other.rs}, c/two.rs}, stray.rs}.
    /// Everything in a reaches b/one.rs, and a/one.rs also reaches a/two.rs
    /// beside it. a/one.rs is a leaf while types are off and a frame while
    /// they are on.
    fn graph() -> ArchitectureGraph {
        graph_of(
            &[
                ".",
                "a",
                "a/one.rs",
                "a/one.rs#type:X",
                "a/two.rs",
                "b",
                "b/one.rs",
                "c",
                "c/one",
                "c/one/inner.rs",
                "c/one/other.rs",
                "c/two.rs",
                "stray.rs",
            ],
            &[
                (".", "a"),
                (".", "b"),
                (".", "c"),
                (".", "stray.rs"),
                ("a", "a/one.rs"),
                ("a", "a/two.rs"),
                ("a/one.rs", "a/one.rs#type:X"),
                ("b", "b/one.rs"),
                ("c", "c/one"),
                ("c", "c/two.rs"),
                ("c/one", "c/one/inner.rs"),
                ("c/one", "c/one/other.rs"),
            ],
            &[
                ("a/one.rs", "b/one.rs"),
                ("a/one.rs#type:X", "b/one.rs"),
                ("a/two.rs", "b/one.rs"),
                ("a/one.rs", "a/two.rs"),
                ("c/one/inner.rs", "b/one.rs"),
            ],
        )
    }

    /// The whole tree of the fixture open, with the types switched off.
    fn structure() -> Cut {
        let mut cut = Cut::whole();
        cut.open
            .extend(["a", "b", "c", "c/one", "a/one.rs"].into_iter().map(id));
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::Types,
        });
        cut
    }

    /// Only the root open: the first layer of the repository as boxes.
    fn closed() -> Cut {
        Cut::whole()
    }

    /// The tree open with every switch on, so the types stand in the
    /// picture too.
    fn everything() -> Cut {
        let mut cut = structure();
        cut.off.clear();
        cut
    }

    /// The tree open and the picture scoped to a.
    fn scoped_to_a() -> Cut {
        let mut cut = structure();
        cut.focus(Some(id("a")));
        cut
    }

    fn view(graph: &ArchitectureGraph, cut: &Cut) -> BoundaryView {
        boundary_view(graph, cut).unwrap()
    }

    fn crossing(from: &Cut, to: &Cut, selection: &Selection) -> Option<Carried> {
        let graph = graph();
        translated(&graph, &view(&graph, from), &view(&graph, to), selection)
    }

    fn carried(from: &Cut, to: &Cut, selection: &Selection) -> Option<Selection> {
        crossing(from, to, selection).map(|carried| carried.selection)
    }

    #[test]
    fn a_selected_boundary_survives_a_coarser_cut_as_its_ancestor() {
        assert_eq!(
            carried(&structure(), &closed(), &Selection::Node(id("a/one.rs"))),
            Some(Selection::Node(id("a")))
        );
    }

    #[test]
    fn a_selected_boundary_a_finer_cut_still_shows_stays_the_selection() {
        assert_eq!(
            carried(&closed(), &structure(), &Selection::Node(id("a"))),
            Some(Selection::Node(id("a"))),
            "opening the directories keeps the directories themselves in the picture"
        );
    }

    #[test]
    fn a_boundary_that_opens_into_a_frame_stays_the_selection_itself() {
        assert_eq!(
            carried(
                &structure(),
                &everything(),
                &Selection::Node(id("a/one.rs"))
            ),
            Some(Selection::Node(id("a/one.rs"))),
            "the reader selected the boundary, not what it holds"
        );
    }

    #[test]
    fn a_boundary_no_visible_boundary_holds_carries_nothing() {
        assert_eq!(
            carried(
                &structure(),
                &scoped_to_a(),
                &Selection::Node(id("c/two.rs"))
            ),
            None,
            "a box outside the scope and partner of nothing in it rolls up to nothing the scoped picture holds"
        );
    }

    #[test]
    fn a_selected_connection_translates_through_its_concrete_relations() {
        assert_eq!(
            carried(
                &structure(),
                &closed(),
                &Selection::Edge(depends("a/one.rs", "b/one.rs"))
            ),
            Some(Selection::Edge(depends("a", "b")))
        );
    }

    #[test]
    fn a_connection_answers_with_the_finer_one_standing_for_most_of_it() {
        assert_eq!(
            carried(&closed(), &structure(), &Selection::Edge(depends("a", "b"))),
            Some(Selection::Edge(depends("a/one.rs", "b/one.rs"))),
            "a/one.rs carries two of the three concrete dependencies, a/two.rs the third"
        );
    }

    #[test]
    fn a_partial_edge_translation_says_so() {
        let piece = crossing(&closed(), &structure(), &Selection::Edge(depends("a", "b")))
            .expect("the connection reappears between the files behind it")
            .piece
            .expect("one of the three concrete dependencies stayed behind");

        assert_eq!((piece.carried, piece.whole), (2, 3));
    }

    #[test]
    fn a_connection_that_came_along_whole_reports_no_piece() {
        let carried = crossing(
            &structure(),
            &closed(),
            &Selection::Edge(depends("a/one.rs", "b/one.rs")),
        )
        .expect("the connection reappears between the directories above it");

        assert!(
            carried.piece.is_none(),
            "a coarser picture gathers the whole connection, and gathers more besides"
        );
    }

    #[test]
    fn a_connection_the_coarser_picture_swallows_leaves_the_boundary_it_departs_selected() {
        assert_eq!(
            carried(
                &structure(),
                &closed(),
                &Selection::Edge(depends("a/one.rs", "a/two.rs"))
            ),
            Some(Selection::Node(id("a"))),
            "a dependency inside one directory draws no edge while it stands closed"
        );
    }

    #[test]
    fn a_connection_with_nothing_concrete_behind_it_survives_where_both_its_ends_do() {
        let planned = Selection::Edge(depends("b/one.rs", "a/two.rs"));
        assert_eq!(
            carried(&structure(), &everything(), &planned),
            Some(planned.clone()),
            "a planned dependency stands for itself alone"
        );
    }

    fn behind<const N: usize>(concrete: [Relation; N]) -> BTreeSet<Relation> {
        concrete.into_iter().collect()
    }

    #[test]
    fn a_tie_between_connections_goes_to_the_heavier_one() {
        let candidates = BTreeMap::from([
            (depends("a", "b"), behind([depends("x", "y")])),
            (
                depends("c", "d"),
                behind([depends("x", "y"), depends("p", "q")]),
            ),
        ]);
        assert_eq!(
            most_alike(&candidates, &behind([depends("x", "y")])),
            Some((&depends("c", "d"), 1)),
            "both stand for the shared dependency, one stands for more besides"
        );
    }

    #[test]
    fn an_even_tie_between_connections_goes_to_the_first_in_order() {
        let candidates = BTreeMap::from([
            (depends("a", "b"), behind([depends("x", "y")])),
            (depends("c", "d"), behind([depends("x", "y")])),
        ]);
        assert_eq!(
            most_alike(&candidates, &behind([depends("x", "y")])),
            Some((&depends("a", "b"), 1))
        );
    }

    #[test]
    fn a_connection_sharing_nothing_answers_nothing() {
        let candidates = BTreeMap::from([(depends("a", "b"), behind([depends("x", "y")]))]);
        assert_eq!(most_alike(&candidates, &behind([depends("p", "q")])), None);
    }
}
