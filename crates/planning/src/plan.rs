use cutaway_architecture::{ArchitectureGraph, Relation};

use crate::annotation::{Annotation, Note, Subject};
use crate::change_set::{ChangeSet, ProposedChange};
use crate::modification::Modification;
use crate::ordered::{Changes, Ordered};

/// A complete markup of an architecture: the proposed changes, each with an
/// optional rationale, the modifications of elements that stay, and
/// annotations on parts that change not at all.
///
/// The plan is the artifact Cutaway exports for an agent to work from and
/// checks against after the work lands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The whole-element questions are answered in [`crate::element`].
    pub(crate) changes: Changes,
    annotations: Ordered<Annotation>,
    /// The modification API lives beside the type it stores, in
    /// [`crate::modification`].
    pub(crate) modifications: Ordered<Modification>,
}

/// One proposed change and why it is proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChange {
    pub change: ProposedChange,
    pub note: Option<Note>,
}

impl Plan {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.as_slice().is_empty()
            && self.annotations.as_slice().is_empty()
            && self.modifications.as_slice().is_empty()
    }

    #[must_use]
    pub fn changes(&self) -> &[PlannedChange] {
        self.changes.as_slice()
    }

    #[must_use]
    pub fn annotations(&self) -> &[Annotation] {
        self.annotations.as_slice()
    }

    pub fn propose(&mut self, change: ProposedChange) -> Result<(), PlanError> {
        self.changes
            .push(PlannedChange { change, note: None })
            .map_err(|refused| PlanError::AlreadyPlanned {
                change: refused.change,
            })
    }

    /// Withdraws a proposed change, note included.
    pub fn retract(&mut self, change: &ProposedChange) -> Result<(), PlanError> {
        self.retract_all([change])
    }

    /// Withdraws every change of `changes`, notes included, in one pass
    /// over the plan. A change the plan does not hold, or one named twice,
    /// is refused as [`PlanError::NotPlanned`] and the plan stays as it was.
    pub fn retract_all<'a>(
        &mut self,
        changes: impl IntoIterator<Item = &'a ProposedChange>,
    ) -> Result<(), PlanError> {
        self.changes
            .remove_all(changes)
            .map_err(|refused| PlanError::NotPlanned {
                change: refused.clone(),
            })
    }

    /// Sets or clears the rationale of an already proposed change.
    pub fn explain(
        &mut self,
        change: &ProposedChange,
        note: Option<Note>,
    ) -> Result<(), PlanError> {
        let planned = self
            .changes
            .get_mut(change)
            .ok_or_else(|| PlanError::NotPlanned {
                change: change.clone(),
            })?;
        planned.note = note;
        Ok(())
    }

    /// Sets or replaces the annotation of a subject.
    pub fn annotate(&mut self, subject: Subject, note: Note) {
        self.annotations.replace(Annotation { subject, note });
    }

    pub fn clear_annotation(&mut self, subject: &Subject) {
        self.annotations.remove(subject);
    }

    #[must_use]
    pub fn annotation_of(&self, subject: &Subject) -> Option<&Note> {
        self.annotations
            .get(subject)
            .map(|annotation| &annotation.note)
    }

    #[must_use]
    pub fn note_of(&self, change: &ProposedChange) -> Option<&Note> {
        self.changes
            .get(change)
            .and_then(|planned| planned.note.as_ref())
    }

    #[must_use]
    pub fn plans_removal_of(&self, relation: &Relation) -> bool {
        self.changes.removes_relation(relation)
    }

    #[must_use]
    pub fn plans_addition_of(&self, relation: &Relation) -> bool {
        self.changes.adds_relation(relation)
    }

    /// The plan's changes as a bare change set, ready to apply to a graph.
    #[must_use]
    pub fn change_set(&self) -> ChangeSet {
        let mut changes = ChangeSet::new();
        for planned in self.changes.as_slice() {
            changes.propose(planned.change.clone());
        }
        changes
    }

    /// The base architecture with this plan's additions drawn into it, for
    /// viewing: a lens rolls a planned element and a planned dependency up
    /// exactly as it rolls the real ones, so what the plan adds stands in
    /// the picture at every cut, the way what the sources declare does.
    ///
    /// The planned elements enter first, so the containment that puts them
    /// where they belong finds them. An addition the graph rejects - an
    /// endpoint the base does not hold, an id it already carries, a second
    /// container for an element, a containment that places an element
    /// inside itself - stays out of the picture without failing it: the plan
    /// may run ahead of the architecture, and a picture must still stand.
    ///
    /// Removals stay out: a severed dependency and an element planned for
    /// removal both still exist, and the picture marks them instead of
    /// hiding them.
    #[must_use]
    pub fn viewed_architecture(&self, base: &ArchitectureGraph) -> ArchitectureGraph {
        let mut graph = base.clone();
        for planned in self.changes.as_slice() {
            if let ProposedChange::AddElement(element) = &planned.change {
                let _ = graph.add_element(element.to_element());
            }
        }
        for planned in self.changes.as_slice() {
            if let ProposedChange::AddRelation(relation) = &planned.change {
                let _ = graph.add_relation(relation.clone());
            }
        }
        graph
    }

    /// How this plan stands toward a group of concrete relations that render
    /// as one connection.
    ///
    /// Planned additions and the rest never mix in one answer: a group that
    /// is entirely planned additions reads as [`GroupStanding::Added`], and
    /// otherwise the additions stand aside - they are not part of the
    /// architecture yet - while the real relations decide. The empty group
    /// is [`GroupStanding::Untouched`]: with nothing concrete behind a
    /// connection, the plan holds no stance on it.
    #[must_use]
    pub fn standing_of<'a>(
        &self,
        concrete: impl IntoIterator<Item = &'a Relation>,
    ) -> GroupStanding {
        let (mut added, mut real, mut removed) = (0, 0, 0);
        for relation in concrete {
            if self.plans_addition_of(relation) {
                added += 1;
            } else {
                real += 1;
                if self.plans_removal_of(relation) {
                    removed += 1;
                }
            }
        }
        if real == 0 {
            return if added > 0 {
                GroupStanding::Added
            } else {
                GroupStanding::Untouched
            };
        }
        match removed {
            0 => GroupStanding::Untouched,
            all if all == real => GroupStanding::Removed,
            some => GroupStanding::PartlyRemoved {
                removed: some,
                of: real,
            },
        }
    }
}

/// What a plan does to a group of concrete relations rendered as one
/// connection. See [`Plan::standing_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStanding {
    /// Nothing in the group is marked; the connection stands as it is.
    Untouched,
    /// Every relation in the group is a planned addition: the connection
    /// exists only in the plan.
    Added,
    /// Every real relation in the group is planned for removal.
    Removed,
    /// Some but not all real relations are planned for removal.
    PartlyRemoved { removed: usize, of: usize },
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("the change is already in the plan")]
    AlreadyPlanned { change: ProposedChange },
    #[error("the change is not in the plan")]
    NotPlanned { change: ProposedChange },
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use cutaway_architecture::{ElementId, RelationKind};

    use super::*;

    fn relation(from: &str, to: &str) -> Relation {
        Relation {
            from: ElementId::new(from).unwrap(),
            to: ElementId::new(to).unwrap(),
            kind: RelationKind::DependsOn,
        }
    }

    #[test]
    fn a_change_can_be_planned_only_once() {
        let mut plan = Plan::new();
        let change = ProposedChange::RemoveRelation(relation("a", "b"));
        plan.propose(change.clone()).unwrap();
        assert_eq!(
            plan.propose(change.clone()),
            Err(PlanError::AlreadyPlanned { change })
        );
    }

    #[test]
    fn retracting_a_change_also_drops_its_note() {
        let mut plan = Plan::new();
        let change = ProposedChange::RemoveRelation(relation("a", "b"));
        plan.propose(change.clone()).unwrap();
        plan.explain(&change, Some(Note::new("cut this").unwrap()))
            .unwrap();
        plan.retract(&change).unwrap();
        plan.propose(change.clone()).unwrap();
        assert_eq!(plan.note_of(&change), None);
    }

    #[test]
    fn annotating_a_subject_twice_replaces_the_note() {
        let mut plan = Plan::new();
        let subject = Subject::Relation(relation("a", "b"));
        plan.annotate(subject.clone(), Note::new("first").unwrap());
        plan.annotate(subject.clone(), Note::new("second").unwrap());
        assert_eq!(
            plan.annotation_of(&subject),
            Some(&Note::new("second").unwrap())
        );
        assert_eq!(plan.annotations().len(), 1);
    }

    #[test]
    fn retracting_a_change_leaves_every_later_change_and_its_note_in_reach() {
        let mut plan = Plan::new();
        let (first, second, third) = (
            ProposedChange::RemoveRelation(relation("a", "b")),
            ProposedChange::AddRelation(relation("a", "c")),
            ProposedChange::RemoveRelation(relation("b", "c")),
        );
        for change in [&first, &second, &third] {
            plan.propose(change.clone()).unwrap();
        }
        plan.explain(&third, Some(Note::new("last").unwrap()))
            .unwrap();
        plan.retract(&first).unwrap();

        assert_eq!(plan.note_of(&third), Some(&Note::new("last").unwrap()));
        plan.explain(&second, Some(Note::new("middle").unwrap()))
            .unwrap();
        assert_eq!(plan.changes()[0].note, Some(Note::new("middle").unwrap()));
        plan.retract(&third).unwrap();
        assert!(!plan.plans_removal_of(&relation("b", "c")));
        assert!(plan.plans_addition_of(&relation("a", "c")));
    }

    #[test]
    fn a_change_retracted_and_proposed_again_is_planned_last() {
        let mut replanned = Plan::new();
        for change in [
            ProposedChange::RemoveRelation(relation("a", "b")),
            ProposedChange::AddRelation(relation("a", "c")),
        ] {
            replanned.propose(change).unwrap();
        }
        let change = ProposedChange::RemoveRelation(relation("a", "b"));
        replanned.retract(&change).unwrap();
        replanned.propose(change.clone()).unwrap();

        let mut planned_once = Plan::new();
        for change in [
            ProposedChange::AddRelation(relation("a", "c")),
            ProposedChange::RemoveRelation(relation("a", "b")),
        ] {
            planned_once.propose(change).unwrap();
        }
        assert!(replanned.plans_removal_of(&relation("a", "b")));
        assert_eq!(replanned, planned_once);
    }

    #[test]
    fn annotating_a_subject_again_moves_its_note_last_and_leaves_the_others_in_reach() {
        let (first, second) = (
            Subject::Relation(relation("a", "b")),
            Subject::Relation(relation("a", "c")),
        );
        let mut reannotated = Plan::new();
        reannotated.annotate(first.clone(), Note::new("one").unwrap());
        reannotated.annotate(second.clone(), Note::new("two").unwrap());
        reannotated.annotate(first.clone(), Note::new("three").unwrap());

        let mut annotated_once = Plan::new();
        annotated_once.annotate(second.clone(), Note::new("two").unwrap());
        annotated_once.annotate(first.clone(), Note::new("three").unwrap());
        assert_eq!(reannotated, annotated_once);

        reannotated.clear_annotation(&second);
        assert_eq!(
            reannotated.annotation_of(&first),
            Some(&Note::new("three").unwrap())
        );
    }

    #[test]
    fn two_planned_elements_sharing_an_id_are_retracted_one_at_a_time() {
        use cutaway_architecture::ElementName;

        use crate::element::{PlannedElement, PlannedKind};

        let [directory, file] = [PlannedKind::Directory, PlannedKind::File].map(|kind| {
            ProposedChange::AddElement(
                PlannedElement::within(
                    &ElementId::new("a").unwrap(),
                    kind,
                    ElementName::new("x").unwrap(),
                )
                .unwrap(),
            )
        });
        let mut plan = Plan::new();
        plan.propose(directory.clone()).unwrap();
        plan.propose(file.clone()).unwrap();

        plan.retract(&directory).unwrap();
        assert!(plan.plans_addition_of_element(&ElementId::new("a/x").unwrap()));
        plan.retract(&file).unwrap();
        assert!(!plan.plans_addition_of_element(&ElementId::new("a/x").unwrap()));
        assert!(plan.is_empty());
    }

    fn five_changes_with_notes() -> (Plan, Vec<ProposedChange>) {
        use cutaway_architecture::ElementName;

        use crate::element::{PlannedElement, PlannedKind};

        let [directory, file] = [PlannedKind::Directory, PlannedKind::File].map(|kind| {
            ProposedChange::AddElement(
                PlannedElement::within(
                    &ElementId::new("a").unwrap(),
                    kind,
                    ElementName::new("x").unwrap(),
                )
                .unwrap(),
            )
        });
        let changes = vec![
            ProposedChange::RemoveRelation(relation("a", "b")),
            directory,
            ProposedChange::AddRelation(relation("a", "c")),
            file,
            ProposedChange::RemoveElement(ElementId::new("b").unwrap()),
        ];
        let mut plan = Plan::new();
        for (number, change) in changes.iter().enumerate() {
            plan.propose(change.clone()).unwrap();
            plan.explain(change, Some(Note::new(format!("note {number}")).unwrap()))
                .unwrap();
        }
        (plan, changes)
    }

    #[test]
    fn retracting_many_changes_at_once_leaves_the_plan_equal_to_retracting_them_one_at_a_time() {
        let (plan, changes) = five_changes_with_notes();
        let leaving = [&changes[3], &changes[0], &changes[2]];

        let mut one_at_a_time = plan.clone();
        for change in leaving {
            one_at_a_time.retract(change).unwrap();
        }
        let mut at_once = plan;
        at_once.retract_all(leaving).unwrap();

        assert_eq!(at_once, one_at_a_time);
        assert_eq!(
            at_once.note_of(&changes[4]),
            Some(&Note::new("note 4").unwrap())
        );
        assert!(at_once.plans_addition_of_element(&ElementId::new("a/x").unwrap()));
        assert!(!at_once.plans_removal_of(&relation("a", "b")));
        at_once.retract_all([&changes[1], &changes[4]]).unwrap();
        assert!(at_once.is_empty());
    }

    #[test]
    fn retracting_many_changes_refuses_them_all_when_one_is_not_in_the_plan() {
        let (plan, changes) = five_changes_with_notes();
        let stranger = ProposedChange::AddRelation(relation("c", "a"));

        let mut retracted = plan.clone();
        assert_eq!(
            retracted.retract_all([&changes[0], &stranger, &changes[2]]),
            Err(PlanError::NotPlanned { change: stranger })
        );
        assert_eq!(retracted, plan);

        assert_eq!(
            retracted.retract_all([&changes[0], &changes[0]]),
            Err(PlanError::NotPlanned {
                change: changes[0].clone()
            }),
            "a change named twice is not in the plan the second time"
        );
        assert_eq!(retracted, plan);
    }

    #[test]
    fn the_change_set_carries_the_changes_in_planning_order() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "b")))
            .unwrap();
        plan.propose(ProposedChange::AddRelation(relation("a", "c")))
            .unwrap();
        assert_eq!(plan.change_set().changes().len(), 2);
    }

    fn graph_of(elements: &[&str], relations: &[(&str, &str)]) -> ArchitectureGraph {
        use cutaway_architecture::{Element, ElementName};
        let mut graph = ArchitectureGraph::new();
        for id in elements {
            graph
                .add_element(Element::directory(
                    ElementId::new(*id).unwrap(),
                    ElementName::new(*id).unwrap(),
                    BTreeSet::new(),
                ))
                .unwrap();
        }
        for (from, to) in relations {
            graph.add_relation(relation(from, to)).unwrap();
        }
        graph
    }

    #[test]
    fn planned_dependency_additions_join_the_graph_a_lens_views() {
        let base = graph_of(&["a", "b"], &[]);
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(relation("a", "b")))
            .unwrap();

        let viewed = plan.viewed_architecture(&base);
        assert!(viewed.holds(&relation("a", "b")));
        assert!(
            base.relations().next().is_none(),
            "the base architecture stays untouched"
        );
    }

    #[test]
    fn a_planned_element_joins_the_graph_a_lens_views_with_its_containment() {
        use cutaway_architecture::ElementName;

        use crate::element::{PlannedElement, PlannedKind};

        let base = graph_of(&["a"], &[]);
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddElement(
            PlannedElement::within(
                &ElementId::new("a").unwrap(),
                PlannedKind::File,
                ElementName::new("new").unwrap(),
            )
            .unwrap(),
        ))
        .unwrap();
        plan.propose(ProposedChange::AddRelation(Relation {
            from: ElementId::new("a").unwrap(),
            to: ElementId::new("a/new").unwrap(),
            kind: RelationKind::Contains,
        }))
        .unwrap();

        let viewed = plan.viewed_architecture(&base);
        assert!(viewed.element(&ElementId::new("a/new").unwrap()).is_some());
        assert_eq!(
            viewed
                .relations()
                .filter(|r| r.kind == RelationKind::Contains)
                .count(),
            1,
            "the element enters before the containment that names it"
        );
    }

    #[test]
    fn an_addition_the_graph_cannot_hold_yet_stays_out_of_the_viewed_graph() {
        let base = graph_of(&["a"], &[]);
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(relation("a", "missing")))
            .unwrap();
        assert_eq!(plan.viewed_architecture(&base), base);
    }

    #[test]
    fn a_planned_containment_of_an_element_that_already_has_one_stays_out() {
        let mut base = graph_of(&["a", "b", "c"], &[]);
        base.add_relation(Relation {
            from: ElementId::new("a").unwrap(),
            to: ElementId::new("b").unwrap(),
            kind: RelationKind::Contains,
        })
        .unwrap();
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(Relation {
            from: ElementId::new("c").unwrap(),
            to: ElementId::new("b").unwrap(),
            kind: RelationKind::Contains,
        }))
        .unwrap();
        assert_eq!(
            plan.viewed_architecture(&base),
            base,
            "one boundary holds an element, and a second answer draws no picture"
        );
    }

    #[test]
    fn a_plan_placing_a_container_inside_its_own_content_still_yields_its_viewed_architecture() {
        let mut base = graph_of(&["a", "b"], &[]);
        base.add_relation(Relation {
            from: ElementId::new("a").unwrap(),
            to: ElementId::new("b").unwrap(),
            kind: RelationKind::Contains,
        })
        .unwrap();
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(Relation {
            from: ElementId::new("b").unwrap(),
            to: ElementId::new("a").unwrap(),
            kind: RelationKind::Contains,
        }))
        .unwrap();
        plan.propose(ProposedChange::AddRelation(relation("b", "a")))
            .unwrap();

        let viewed = plan.viewed_architecture(&base);
        assert!(
            !viewed.holds(&Relation {
                from: ElementId::new("b").unwrap(),
                to: ElementId::new("a").unwrap(),
                kind: RelationKind::Contains,
            }),
            "an element inside itself draws no picture"
        );
        assert!(
            viewed.holds(&relation("b", "a")),
            "the rest of the plan still stands"
        );
    }

    #[test]
    fn a_planned_removal_keeps_its_relation_in_the_viewed_graph() {
        let base = graph_of(&["a", "b"], &[("a", "b")]);
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "b")))
            .unwrap();
        assert_eq!(
            plan.viewed_architecture(&base),
            base,
            "a severed dependency still exists; the picture marks it instead of hiding it"
        );
    }

    #[test]
    fn an_element_planned_for_removal_stays_in_the_viewed_graph() {
        let base = graph_of(&["a", "b"], &[("a", "b")]);
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveElement(ElementId::new("b").unwrap()))
            .unwrap();
        assert_eq!(
            plan.viewed_architecture(&base),
            base,
            "the picture marks what is going instead of hiding it"
        );
    }

    #[test]
    fn a_group_the_plan_never_mentions_is_untouched() {
        assert_eq!(
            Plan::new().standing_of([relation("a", "b")].iter()),
            GroupStanding::Untouched
        );
        assert_eq!(
            Plan::new().standing_of(std::iter::empty::<&Relation>()),
            GroupStanding::Untouched
        );
    }

    #[test]
    fn a_group_with_every_relation_planned_for_removal_reads_as_removed() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "b")))
            .unwrap();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "c")))
            .unwrap();
        assert_eq!(
            plan.standing_of([relation("a", "b"), relation("a", "c")].iter()),
            GroupStanding::Removed
        );
    }

    #[test]
    fn a_group_with_part_of_its_relations_planned_for_removal_reads_as_partly_removed() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "b")))
            .unwrap();
        assert_eq!(
            plan.standing_of([relation("a", "b"), relation("a", "c")].iter()),
            GroupStanding::PartlyRemoved { removed: 1, of: 2 }
        );
    }

    #[test]
    fn a_group_of_planned_additions_alone_reads_as_added() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(relation("a", "b")))
            .unwrap();
        assert_eq!(
            plan.standing_of([relation("a", "b")].iter()),
            GroupStanding::Added
        );
    }

    #[test]
    fn an_addition_folded_among_real_relations_leaves_the_real_ones_deciding() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(relation("a", "b")))
            .unwrap();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "c")))
            .unwrap();
        assert_eq!(
            plan.standing_of([relation("a", "b"), relation("a", "c")].iter()),
            GroupStanding::Removed,
            "the planned addition stands aside; the one real relation is removed"
        );
    }
}
