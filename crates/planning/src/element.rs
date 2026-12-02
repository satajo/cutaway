//! Planning whole elements: what a plan states to remove one, what it
//! states to add one, and what a planned element is.
//!
//! # Removal takes the subtree
//!
//! A removal takes the containment subtree of its element with it, so one
//! entry on the root of a subtree is the whole intent and nothing inside it
//! needs an entry of its own. What does need stating is every dependency
//! that crosses the border of that subtree: the element cannot leave while
//! something outside it still reaches in, or while it still reaches out.
//! The couplings interior to the subtree go with it unstated, and so does
//! the containment - the one inside the subtree and the one that puts the
//! element where it sits alike. Where a thing sits is the architecture's
//! answer; the plan states the couplings that must be undone by hand.
//!
//! # An addition is what the picture is made of
//!
//! A plan adds directories and files inside a directory, and types and
//! functions inside a file. A planned element carries the id an inspection
//! mints for it once it is created where the plan puts it: a directory or a
//! file is the path it is to be created at, a type or a function is its
//! file, its kind and its name. Whoever implements the plan creates the
//! element there, and the next inspection finds it under the same id, so
//! every note and relation the plan states about it keeps its subject. The
//! place is free: no inspected element and no other planned element carries
//! the id.

use std::collections::BTreeSet;
use std::fmt;

use cutaway_architecture::{
    ArchitectureGraph, DeclarationKind, Element, ElementId, ElementKind, ElementName,
    InvalidPathSegment, PathSegment, Relation, RelationKind,
};

use crate::change_set::ProposedChange;
use crate::containment::{containment_parents, lies_within};
use crate::plan::Plan;

/// The kinds of element a plan can add.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlannedKind {
    /// Goes inside a directory.
    Directory,
    /// Goes inside a directory.
    File,
    /// Goes inside a file.
    Type,
    /// Goes inside a file.
    Function,
}

impl PlannedKind {
    fn fits_inside(self, parent: ElementKind) -> bool {
        matches!(
            (parent, self),
            (ElementKind::Directory, Self::Directory | Self::File)
                | (ElementKind::File, Self::Type | Self::Function)
        )
    }
}

impl From<PlannedKind> for ElementKind {
    fn from(kind: PlannedKind) -> Self {
        match kind {
            PlannedKind::Directory => Self::Directory,
            PlannedKind::File => Self::File,
            PlannedKind::Type => Self::Type,
            PlannedKind::Function => Self::Function,
        }
    }
}

impl fmt::Display for PlannedKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Directory => "directory",
            Self::File => "file",
            Self::Type => "type",
            Self::Function => "function",
        })
    }
}

/// An element that exists only in a plan. It is one of the kinds a plan can
/// add, and it carries nothing an inspection reads: no mark, no
/// fingerprint, no analyzer. A planned directory or file is named by one
/// path segment, as the tree names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedElement {
    pub id: ElementId,
    name: ElementName,
    kind: PlannedKind,
}

impl PlannedElement {
    /// A planned element of `kind` named `name` inside the element `parent`
    /// identifies, under the id an inspection mints for it once it is
    /// created there. Only the id of the parent takes part: whether the
    /// parent can hold `kind` is for whoever holds the parent itself to
    /// know, as [`PlannedElement::inside`] does.
    pub fn within(
        parent: &ElementId,
        kind: PlannedKind,
        name: ElementName,
    ) -> Result<Self, InvalidPlannedName> {
        let id = match kind {
            PlannedKind::Directory | PlannedKind::File => {
                ElementId::child(parent, &path_segment(kind, &name)?)
            }
            PlannedKind::Type => ElementId::declaration(parent, DeclarationKind::Type, &name),
            PlannedKind::Function => {
                ElementId::declaration(parent, DeclarationKind::Function, &name)
            }
        };
        Ok(Self { id, name, kind })
    }

    /// A planned element of `kind` named `name` inside `parent`, under the
    /// id an inspection mints for it once it is created there.
    pub fn inside(
        parent: &Element,
        kind: PlannedKind,
        name: ElementName,
    ) -> Result<Self, AdditionError> {
        if !kind.fits_inside(parent.kind()) {
            return Err(AdditionError::UnfitParent {
                parent: parent.id.clone(),
                kind,
            });
        }
        Ok(Self::within(&parent.id, kind, name)?)
    }

    #[must_use]
    pub fn name(&self) -> &ElementName {
        &self.name
    }

    #[must_use]
    pub fn kind(&self) -> PlannedKind {
        self.kind
    }

    /// The element a graph holds for this planned one.
    #[must_use]
    pub fn to_element(&self) -> Element {
        let (id, name) = (self.id.clone(), self.name.clone());
        match self.kind {
            PlannedKind::Directory => Element::directory(id, name, BTreeSet::new()),
            PlannedKind::File => Element::file(id, name, None),
            PlannedKind::Type => Element::declaration(id, name, DeclarationKind::Type, None),
            PlannedKind::Function => {
                Element::declaration(id, name, DeclarationKind::Function, None)
            }
        }
    }
}

fn path_segment(kind: PlannedKind, name: &ElementName) -> Result<PathSegment, InvalidPlannedName> {
    PathSegment::new(name.as_str()).map_err(|source| InvalidPlannedName { kind, source })
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the name of a planned {kind} must be one path segment: {source}")]
pub struct InvalidPlannedName {
    pub kind: PlannedKind,
    pub source: InvalidPathSegment,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdditionError {
    #[error("{parent} is not in the architecture")]
    UnknownParent { parent: ElementId },
    #[error(
        "{parent} cannot hold a planned {kind}: a directory holds directories and files, \
         a file holds types and functions"
    )]
    UnfitParent {
        parent: ElementId,
        kind: PlannedKind,
    },
    #[error(transparent)]
    Name(#[from] InvalidPlannedName),
    #[error("{id} is already there")]
    AlreadyThere { id: ElementId },
}

/// What a plan must gain to add an element of `kind` named `name` inside
/// `parent`: the planned element, and the containment that puts it there.
///
/// `viewed` is the architecture the plan is drawn on, its own additions
/// drawn in ([`Plan::viewed_architecture`]). The parent is one of its
/// elements, and the planned element takes an id none of them carries: an
/// inspected element and one the plan already adds are both there already.
///
/// The entries come in the order a change set applies them: the element
/// before the relation that names it.
pub fn addition_of_element(
    viewed: &ArchitectureGraph,
    parent: &ElementId,
    kind: PlannedKind,
    name: &ElementName,
) -> Result<Vec<ProposedChange>, AdditionError> {
    let parent = viewed
        .element(parent)
        .ok_or_else(|| AdditionError::UnknownParent {
            parent: parent.clone(),
        })?;
    let element = PlannedElement::inside(parent, kind, name.clone())?;
    if viewed.element(&element.id).is_some() {
        return Err(AdditionError::AlreadyThere { id: element.id });
    }
    let containment = Relation {
        from: parent.id.clone(),
        to: element.id.clone(),
        kind: RelationKind::Contains,
    };
    Ok(vec![
        ProposedChange::AddElement(element),
        ProposedChange::AddRelation(containment),
    ])
}

impl Plan {
    #[must_use]
    pub fn plans_removal_of_element(&self, id: &ElementId) -> bool {
        self.changes().iter().any(|planned| {
            matches!(&planned.change, ProposedChange::RemoveElement(removed) if removed == id)
        })
    }

    #[must_use]
    pub fn plans_addition_of_element(&self, id: &ElementId) -> bool {
        self.changes().iter().any(|planned| {
            matches!(&planned.change, ProposedChange::AddElement(added) if added.id == *id)
        })
    }

    /// The element whose planned removal takes `id` with it: `id` itself,
    /// or the nearest boundary above it the plan removes. None while no
    /// removal reaches it.
    #[must_use]
    pub fn removal_root_of(&self, id: &ElementId, base: &ArchitectureGraph) -> Option<ElementId> {
        let parents = containment_parents(base);
        let mut seen = BTreeSet::new();
        let mut current = Some(id.clone());
        while let Some(id) = current {
            if self.plans_removal_of_element(&id) {
                return Some(id);
            }
            if !seen.insert(id.clone()) {
                return None;
            }
            current = parents.get(&id).cloned();
        }
        None
    }

    /// What this plan must gain to remove `id`: the removal of every
    /// concrete dependency that crosses the border of what `id` contains,
    /// and the removal of `id` itself last, in the order a change set
    /// applies them.
    ///
    /// `base` is the architecture the sources declare: the crossings are
    /// real couplings that must go before the element can.
    ///
    /// Entries the plan already carries stay out, so every answer can be
    /// proposed without meeting one twice.
    #[must_use]
    pub fn removal_of_element(
        &self,
        id: &ElementId,
        base: &ArchitectureGraph,
    ) -> Vec<ProposedChange> {
        let parents = containment_parents(base);
        let mut changes: Vec<ProposedChange> = base
            .relations()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .filter(|relation| {
                // A dependency with both ends inside is interior to the
                // subtree and goes with it; one with neither end inside is
                // no business of this removal.
                lies_within(&relation.from, id, &parents) != lies_within(&relation.to, id, &parents)
            })
            .filter(|relation| !self.plans_removal_of(relation))
            .map(|relation| ProposedChange::RemoveRelation(relation.clone()))
            .collect();
        if !self.plans_removal_of_element(id) {
            changes.push(ProposedChange::RemoveElement(id.clone()));
        }
        changes
    }

    /// What this plan already carries about the removal of `id`: the entry
    /// on the element, and every planned dependency removal that touches
    /// its containment subtree. Retracting all of them puts the element and
    /// its couplings back.
    #[must_use]
    pub fn planned_removal_of_element(
        &self,
        id: &ElementId,
        base: &ArchitectureGraph,
    ) -> Vec<ProposedChange> {
        let parents = containment_parents(base);
        self.changes()
            .iter()
            .map(|planned| &planned.change)
            .filter(|change| match change {
                ProposedChange::RemoveElement(removed) => removed == id,
                ProposedChange::RemoveRelation(relation) => {
                    lies_within(&relation.from, id, &parents)
                        || lies_within(&relation.to, id, &parents)
                }
                _ => false,
            })
            .cloned()
            .collect()
    }

    /// What this plan carries about the addition of `id`: the element
    /// itself, every planned element inside it, and every planned relation
    /// that touches any of them - the containment that puts them where they
    /// are included. Retracting all of them erases the addition.
    ///
    /// `base` is the architecture the picture shows, this plan's own
    /// additions drawn in ([`Plan::viewed_architecture`]): a planned
    /// element sits in the containment only there.
    #[must_use]
    pub fn planned_addition_of_element(
        &self,
        id: &ElementId,
        base: &ArchitectureGraph,
    ) -> Vec<ProposedChange> {
        let parents = containment_parents(base);
        let inside: BTreeSet<ElementId> = self
            .changes()
            .iter()
            .filter_map(|planned| match &planned.change {
                ProposedChange::AddElement(element) => Some(&element.id),
                _ => None,
            })
            .filter(|planned| lies_within(planned, id, &parents))
            .cloned()
            .collect();
        self.changes()
            .iter()
            .map(|planned| &planned.change)
            .filter(|change| match change {
                ProposedChange::AddElement(element) => inside.contains(&element.id),
                ProposedChange::AddRelation(relation) => {
                    inside.contains(&relation.from) || inside.contains(&relation.to)
                }
                _ => false,
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn name(text: &str) -> ElementName {
        ElementName::new(text).unwrap()
    }

    fn directory(path: &str, named: &str) -> Element {
        Element::directory(id(path), name(named), BTreeSet::new())
    }

    fn file(path: &str, named: &str) -> Element {
        Element::file(id(path), name(named), None)
    }

    fn declaration(path: &str, named: &str, kind: DeclarationKind) -> Element {
        Element::declaration(id(path), name(named), kind, None)
    }

    fn depends(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::DependsOn,
        }
    }

    fn contains(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::Contains,
        }
    }

    fn planned(
        parent: &Element,
        kind: PlannedKind,
        named: &str,
    ) -> Result<ElementId, AdditionError> {
        PlannedElement::inside(parent, kind, name(named)).map(|element| element.id)
    }

    /// . ⊃ {a, b}, a ⊃ a/lib.rs ⊃ a/lib.rs#type:X, b ⊃ b/lib.rs. The type
    /// reaches b/lib.rs, b/lib.rs reaches a/lib.rs, and a/lib.rs reaches the
    /// type it holds itself.
    fn base() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        for element in [
            directory(".", "repo"),
            directory("a", "a"),
            directory("b", "b"),
            file("a/lib.rs", "lib.rs"),
            declaration("a/lib.rs#type:X", "X", DeclarationKind::Type),
            file("b/lib.rs", "lib.rs"),
        ] {
            graph.add_element(element).unwrap();
        }
        for (from, to) in [
            (".", "a"),
            (".", "b"),
            ("a", "a/lib.rs"),
            ("a/lib.rs", "a/lib.rs#type:X"),
            ("b", "b/lib.rs"),
        ] {
            graph.add_relation(contains(from, to)).unwrap();
        }
        for (from, to) in [
            ("a/lib.rs#type:X", "b/lib.rs"),
            ("b/lib.rs", "a/lib.rs"),
            ("a/lib.rs", "a/lib.rs#type:X"),
        ] {
            graph.add_relation(depends(from, to)).unwrap();
        }
        graph
    }

    #[test]
    fn a_planned_directory_or_file_in_the_root_is_named_by_its_segment_alone() {
        let root = directory(".", "repo");
        assert_eq!(
            planned(&root, PlannedKind::File, "notes.md"),
            Ok(id("notes.md"))
        );
        assert_eq!(
            planned(&root, PlannedKind::Directory, "engine"),
            Ok(id("engine"))
        );
    }

    #[test]
    fn a_planned_directory_or_file_is_the_path_it_is_to_be_created_at() {
        let parent = directory("a/src", "src");
        assert_eq!(
            planned(&parent, PlannedKind::Directory, "wiring"),
            Ok(id("a/src/wiring"))
        );
        assert_eq!(
            planned(&parent, PlannedKind::File, "wiring.rs"),
            Ok(id("a/src/wiring.rs"))
        );
    }

    #[test]
    fn a_planned_type_or_function_is_named_by_its_file_its_kind_and_its_name() {
        let parent = file("a/lib.rs", "lib.rs");
        assert_eq!(
            planned(&parent, PlannedKind::Type, "Port"),
            Ok(id("a/lib.rs#type:Port"))
        );
        assert_eq!(
            planned(&parent, PlannedKind::Function, "run"),
            Ok(id("a/lib.rs#function:run"))
        );
    }

    #[test]
    fn a_planned_directory_or_file_named_by_anything_but_one_path_segment_is_refused() {
        let parent = directory("a", "a");
        for kind in [PlannedKind::Directory, PlannedKind::File] {
            for (named, refusal) in [
                (
                    "src/lib.rs",
                    InvalidPathSegment::Separator {
                        segment: "src/lib.rs".to_owned(),
                    },
                ),
                (".", InvalidPathSegment::CurrentDirectory),
                ("..", InvalidPathSegment::ParentDirectory),
            ] {
                assert_eq!(
                    planned(&parent, kind, named),
                    Err(AdditionError::Name(InvalidPlannedName {
                        kind,
                        source: refusal
                    }))
                );
            }
        }
    }

    #[test]
    fn a_directory_or_file_placed_by_the_id_of_its_parent_is_named_by_one_path_segment() {
        for kind in [PlannedKind::Directory, PlannedKind::File] {
            assert_eq!(
                PlannedElement::within(&id("a"), kind, name("src/lib.rs")),
                Err(InvalidPlannedName {
                    kind,
                    source: InvalidPathSegment::Separator {
                        segment: "src/lib.rs".to_owned()
                    }
                })
            );
        }
    }

    #[test]
    fn a_planned_type_or_function_takes_any_element_name() {
        let parent = file("a/lib.rs", "lib.rs");
        assert_eq!(
            planned(&parent, PlannedKind::Function, "Config::new"),
            Ok(id("a/lib.rs#function:Config::new"))
        );
    }

    #[test]
    fn a_directory_holds_no_planned_type_or_function() {
        let parent = directory("a", "a");
        for kind in [PlannedKind::Type, PlannedKind::Function] {
            assert_eq!(
                planned(&parent, kind, "Port"),
                Err(AdditionError::UnfitParent {
                    parent: id("a"),
                    kind
                })
            );
        }
    }

    #[test]
    fn a_file_holds_no_planned_directory_or_file() {
        let parent = file("a/lib.rs", "lib.rs");
        for kind in [PlannedKind::Directory, PlannedKind::File] {
            assert_eq!(
                planned(&parent, kind, "wiring"),
                Err(AdditionError::UnfitParent {
                    parent: id("a/lib.rs"),
                    kind
                })
            );
        }
    }

    #[test]
    fn a_declaration_holds_nothing_a_plan_adds() {
        for kind in [
            DeclarationKind::Module,
            DeclarationKind::Type,
            DeclarationKind::Function,
        ] {
            let parent = declaration("a/lib.rs#x", "x", kind);
            for planned_kind in [
                PlannedKind::Directory,
                PlannedKind::File,
                PlannedKind::Type,
                PlannedKind::Function,
            ] {
                assert_eq!(
                    planned(&parent, planned_kind, "inner"),
                    Err(AdditionError::UnfitParent {
                        parent: id("a/lib.rs#x"),
                        kind: planned_kind
                    }),
                    "a {kind:?} holds no planned {planned_kind}"
                );
            }
        }
    }

    #[test]
    fn a_planned_element_becomes_an_element_with_nothing_an_inspection_reads() {
        for (kind, element_kind) in [
            (PlannedKind::Directory, ElementKind::Directory),
            (PlannedKind::File, ElementKind::File),
            (PlannedKind::Type, ElementKind::Type),
            (PlannedKind::Function, ElementKind::Function),
        ] {
            let planned = PlannedElement::within(&id("a"), kind, name("wiring")).unwrap();
            let element = planned.to_element();
            assert_eq!(element.id, planned.id);
            assert_eq!(element.name(), &name("wiring"));
            assert_eq!(element.kind(), element_kind);
            assert!(element.marks().is_empty(), "{kind} carries no mark");
            assert_eq!(element.fingerprint(), None, "{kind} carries no fingerprint");
            assert_eq!(element.analyzer(), None, "{kind} carries no analyzer");
        }
    }

    #[test]
    fn adding_an_element_states_the_element_before_the_containment() {
        let changes =
            addition_of_element(&base(), &id("a"), PlannedKind::Directory, &name("wiring"))
                .unwrap();
        assert_eq!(
            changes,
            vec![
                ProposedChange::AddElement(
                    PlannedElement::within(&id("a"), PlannedKind::Directory, name("wiring"))
                        .unwrap()
                ),
                ProposedChange::AddRelation(contains("a", "a/wiring")),
            ]
        );
    }

    #[test]
    fn an_element_is_not_added_where_an_inspected_one_already_stands() {
        for (parent, kind, named, taken) in [
            ("a", PlannedKind::File, "lib.rs", "a/lib.rs"),
            ("a", PlannedKind::Directory, "lib.rs", "a/lib.rs"),
            ("a/lib.rs", PlannedKind::Type, "X", "a/lib.rs#type:X"),
        ] {
            assert_eq!(
                addition_of_element(&base(), &id(parent), kind, &name(named)),
                Err(AdditionError::AlreadyThere { id: id(taken) }),
                "a {kind} named {named} inside {parent}"
            );
        }
    }

    #[test]
    fn an_element_is_not_added_where_the_plan_already_adds_one() {
        let mut plan = Plan::new();
        for change in
            addition_of_element(&base(), &id("."), PlannedKind::Directory, &name("engine")).unwrap()
        {
            plan.propose(change).unwrap();
        }
        let viewed = plan.viewed_architecture(&base());
        for kind in [PlannedKind::Directory, PlannedKind::File] {
            assert_eq!(
                addition_of_element(&viewed, &id("."), kind, &name("engine")),
                Err(AdditionError::AlreadyThere { id: id("engine") }),
                "a {kind} named engine inside the root"
            );
        }
    }

    #[test]
    fn an_element_is_not_added_inside_a_parent_the_architecture_does_not_hold() {
        assert_eq!(
            addition_of_element(&base(), &id("c"), PlannedKind::File, &name("lib.rs")),
            Err(AdditionError::UnknownParent { parent: id("c") })
        );
    }

    #[test]
    fn removing_an_element_severs_every_dependency_that_crosses_its_border() {
        let changes = Plan::new().removal_of_element(&id("a"), &base());
        assert_eq!(
            changes,
            vec![
                ProposedChange::RemoveRelation(depends("a/lib.rs#type:X", "b/lib.rs")),
                ProposedChange::RemoveRelation(depends("b/lib.rs", "a/lib.rs")),
                ProposedChange::RemoveElement(id("a")),
            ],
            "both directions cross; the couplings inside the directory stay unstated"
        );
    }

    #[test]
    fn removing_an_element_leaves_the_containment_inside_it_unstated() {
        let changes = Plan::new().removal_of_element(&id("a"), &base());
        assert!(
            changes.iter().all(
                |change| !matches!(change, ProposedChange::RemoveRelation(relation)
                    if relation.kind == RelationKind::Contains)
            ),
            "an entry for the root of a subtree is the whole intent: {changes:?}"
        );
        assert_eq!(
            changes
                .iter()
                .filter(|change| matches!(change, ProposedChange::RemoveElement(_)))
                .count(),
            1,
            "nothing inside the subtree gains a removal of its own"
        );
    }

    #[test]
    fn a_severing_the_plan_already_carries_is_not_stated_twice() {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(depends(
            "a/lib.rs#type:X",
            "b/lib.rs",
        )))
        .unwrap();
        assert_eq!(
            plan.removal_of_element(&id("a"), &base()),
            vec![
                ProposedChange::RemoveRelation(depends("b/lib.rs", "a/lib.rs")),
                ProposedChange::RemoveElement(id("a")),
            ]
        );
    }

    fn removing_directory_a() -> Plan {
        let mut plan = Plan::new();
        for change in Plan::new().removal_of_element(&id("a"), &base()) {
            plan.propose(change).unwrap();
        }
        plan
    }

    #[test]
    fn a_planned_removal_reaches_everything_inside_the_element_it_names() {
        let plan = removing_directory_a();
        for inside in ["a", "a/lib.rs", "a/lib.rs#type:X"] {
            assert_eq!(
                plan.removal_root_of(&id(inside), &base()),
                Some(id("a")),
                "{inside} goes with the directory that holds it"
            );
        }
        assert_eq!(plan.removal_root_of(&id("b/lib.rs"), &base()), None);
    }

    #[test]
    fn restoring_an_element_withdraws_its_removal_and_every_severing_with_it() {
        let plan = removing_directory_a();
        let planned = plan.planned_removal_of_element(&id("a"), &base());
        assert_eq!(planned.len(), 3);

        let mut restored = plan.clone();
        for change in planned {
            restored.retract(&change).unwrap();
        }
        assert!(restored.is_empty());
    }

    #[test]
    fn erasing_a_planned_element_takes_the_planned_elements_inside_it() {
        let mut plan = Plan::new();
        for (parent, kind, named) in [
            (".", PlannedKind::Directory, "engine"),
            ("engine", PlannedKind::File, "wiring.rs"),
        ] {
            let viewed = plan.viewed_architecture(&base());
            for change in addition_of_element(&viewed, &id(parent), kind, &name(named)).unwrap() {
                plan.propose(change).unwrap();
            }
        }
        plan.propose(ProposedChange::AddRelation(depends(
            "b/lib.rs",
            "engine/wiring.rs",
        )))
        .unwrap();
        let viewed = plan.viewed_architecture(&base());

        let planned = plan.planned_addition_of_element(&id("engine"), &viewed);
        assert_eq!(
            planned.len(),
            5,
            "the directory and its containment, the file inside it and its containment, \
             and the dependency drawn to the file"
        );
        let mut erased = plan.clone();
        for change in planned {
            erased.retract(&change).unwrap();
        }
        assert!(erased.is_empty());
    }
}
