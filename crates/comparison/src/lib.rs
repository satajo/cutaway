//! Compares two versions of an architecture.
//!
//! Given the architecture graphs of two versions of the same project, this
//! crate answers three questions, each built on the one before it:
//!
//! - What appeared and what disappeared: [`ArchitectureDelta`], a plain list
//!   of added and removed elements and relations.
//! - What the picture lays out: the union graph, everything either version
//!   holds, so one drawing carries both versions at once. An element both
//!   versions hold enters as the newer one and stands where it is arriving,
//!   because a picture nests as a tree. A dependency both versions hold
//!   carries the origins that witnessed it in either.
//! - What each drawn box says about the change: [`Comparison::readings_at`],
//!   which attributes every change to the nearest boundary the picture
//!   actually draws.
//!
//! Elements match by id across versions. An id is a path, so an element whose
//! id survives is the same element under the same name; it changed when its
//! kind or its contents differ. A file that moved is one element removed and
//! another added.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{
    ArchitectureGraph, DependencyOrigin, Element, ElementId, Relation, RelationKind,
};

/// The difference between two versions of an architecture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchitectureDelta {
    pub added_elements: Vec<Element>,
    pub removed_elements: Vec<Element>,
    /// Elements present in both versions that differ in kind, or in
    /// fingerprint where both versions carry one; a `None` on either side is
    /// absence of evidence, not a change. The list holds the after shape.
    pub changed_elements: Vec<Element>,
    pub added_relations: Vec<Relation>,
    pub removed_relations: Vec<Relation>,
}

impl ArchitectureDelta {
    #[must_use]
    pub fn between(before: &ArchitectureGraph, after: &ArchitectureGraph) -> Self {
        Self {
            added_elements: after
                .elements()
                .filter(|element| before.element(&element.id).is_none())
                .cloned()
                .collect(),
            removed_elements: before
                .elements()
                .filter(|element| after.element(&element.id).is_none())
                .cloned()
                .collect(),
            changed_elements: after
                .elements()
                .filter(|element| {
                    before
                        .element(&element.id)
                        .is_some_and(|earlier| differs(earlier, element))
                })
                .cloned()
                .collect(),
            added_relations: after
                .relations()
                .filter(|relation| !before.relations().any(|r| r == *relation))
                .cloned()
                .collect(),
            removed_relations: before
                .relations()
                .filter(|relation| !after.relations().any(|r| r == *relation))
                .cloned()
                .collect(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added_elements.is_empty()
            && self.removed_elements.is_empty()
            && self.changed_elements.is_empty()
            && self.added_relations.is_empty()
            && self.removed_relations.is_empty()
    }
}

/// Whether an element whose id survived differs between the versions: in
/// kind - a directory that became a file - or in fingerprint where both
/// versions carry one. A fingerprint on one side alone is absence of
/// evidence, not a change.
///
/// The name cannot differ, because the id is the path. Marks take no part: a
/// mark comes from a manifest, and the manifest file's own fingerprint
/// already reads the change, so a package renamed in its manifest reads as
/// that file modified and leaves its directory unchanged.
fn differs(before: &Element, after: &Element) -> bool {
    before.kind() != after.kind()
        || matches!(
            (before.fingerprint(), after.fingerprint()),
            (Some(earlier), Some(later)) if earlier != later
        )
}

/// Two versions of one architecture, held together: the union graph the
/// picture lays out, and the delta that says what changed between them.
///
/// The picture draws the union, so a box exists wherever either version has
/// something to say, and asks this type how each box reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    union: ArchitectureGraph,
    delta: ArchitectureDelta,
    elements: BTreeMap<ElementId, Presence>,
    relations: BTreeMap<Relation, Presence>,
    /// The containment parents of every contained element of the union.
    ///
    /// Containment forks where an element moved: the union then holds a
    /// `Contains` edge from the parent of each version. The climb to the
    /// nearest rendered boundary walks every parent, so a moved element still
    /// speaks from the nearest boundary that held it in either version.
    parents: BTreeMap<ElementId, BTreeSet<ElementId>>,
}

impl Comparison {
    #[must_use]
    pub fn between(before: &ArchitectureGraph, after: &ArchitectureGraph) -> Self {
        let union = union_of(before, after);
        let elements = union
            .elements()
            .map(|element| {
                let presence = Presence::of(
                    before.element(&element.id).is_some(),
                    after.element(&element.id).is_some(),
                )
                .expect("every union element comes from one of the two versions");
                (element.id.clone(), presence)
            })
            .collect();
        let relations = union
            .relations()
            .map(|relation| {
                let presence = Presence::of(
                    before.relations().any(|r| r == relation),
                    after.relations().any(|r| r == relation),
                )
                .expect("every union relation comes from one of the two versions");
                (relation.clone(), presence)
            })
            .collect();
        Self {
            // Both versions speak here, while the union draws the newer
            // place alone: a change out of sight must still reach whichever
            // boundary held the element, in either version.
            parents: containment_parents(before.relations().chain(after.relations())),
            delta: ArchitectureDelta::between(before, after),
            elements,
            relations,
            union,
        }
    }

    /// The graph the comparison picture lays out: everything either version
    /// holds, with a survivor drawn where it is arriving.
    #[must_use]
    pub fn union(&self) -> &ArchitectureGraph {
        &self.union
    }

    #[must_use]
    pub fn delta(&self) -> &ArchitectureDelta {
        &self.delta
    }

    /// Where the element stands across the two versions, and `None` while
    /// neither version holds it. Callers ask about members of the union, so
    /// `None` means the question was about something else entirely.
    #[must_use]
    pub fn presence_of_element(&self, id: &ElementId) -> Option<Presence> {
        self.elements.get(id).copied()
    }

    /// Where the relation stands across the two versions, and `None` while
    /// neither version holds it.
    #[must_use]
    pub fn presence_of_relation(&self, relation: &Relation) -> Option<Presence> {
        self.relations.get(relation).copied()
    }

    /// How each drawn boundary reads, given the set of boundaries the picture
    /// renders. Boundaries the comparison does not touch stay out of the map,
    /// so the picture draws them as the architecture has them.
    ///
    /// Every change speaks from the nearest rendered boundary at or above it,
    /// the same way a rolled-up edge attaches to the nearest boundary that
    /// draws: a boundary that arrives reads [`ElementChange::Added`], one that
    /// goes reads [`ElementChange::Removed`], and one that survives while
    /// something changes out of sight inside it reads
    /// [`ElementChange::Modified`].
    ///
    /// `folded` maps every directory the picture folds away to the box that
    /// stands for it: the box of a chain of directories that each hold
    /// exactly one directory, carrying the id of the deepest one. A
    /// folded-away directory whose box is rendered is drawn, as that box: it
    /// is no change out of sight inside the box above it, and a change at or
    /// below it speaks from its box. An entry whose box is not rendered stands
    /// for nothing drawn. The box reads from its own presence alone, because
    /// every directory of one folded chain has the same presence: a chain
    /// folds only while each of its directories holds exactly one child
    /// across both versions together.
    #[must_use]
    pub fn readings_at(
        &self,
        rendered: &BTreeSet<ElementId>,
        folded: &BTreeMap<ElementId, ElementId>,
    ) -> BTreeMap<ElementId, ElementChange> {
        let drawing = Drawing { rendered, folded };
        let mut readings = BTreeMap::new();
        for id in rendered {
            let reading = match self.presence_of_element(id) {
                Some(Presence::OnlyAfter) => ElementChange::Added,
                Some(Presence::OnlyBefore) => ElementChange::Removed,
                // A surviving boundary speaks for what changed inside it, and
                // an id outside the union draws nothing to speak with.
                Some(Presence::InBoth) | None => continue,
            };
            readings.insert(id.clone(), reading);
        }

        for boundary in self.boundaries_hiding_change(&drawing) {
            // Added and Removed win over Modified: what is arriving or going
            // is not "changed inside". Only a boundary present in both
            // versions hides a change, and the loop above marked no such
            // boundary, so no reading is overwritten here.
            readings.insert(boundary, ElementChange::Modified);
        }
        readings
    }

    /// The rendered boundaries that survive both versions and carry a
    /// change: churn hidden inside them, or a change of the element itself -
    /// its kind or its contents.
    ///
    /// A folded-away directory whose box is rendered is drawn as that box, so
    /// its arrival or departure is no churn inside the boundary above it.
    fn boundaries_hiding_change(&self, drawing: &Drawing) -> BTreeSet<ElementId> {
        let mut hiding = BTreeSet::new();

        // An element that appeared or disappeared without being drawn itself
        // is churn inside whatever boundary holds it.
        let churned = self
            .delta
            .added_elements
            .iter()
            .chain(&self.delta.removed_elements)
            .map(|element| &element.id)
            .filter(|id| drawing.box_of(id).is_none());
        hiding.extend(churned.filter_map(|id| self.nearest_rendered(drawing, id)));

        // A changed element speaks from wherever it is drawn: from its own box
        // when drawn - the climb starts at the element, so a drawn one answers
        // with its box - and from the nearest rendered boundary above it
        // otherwise.
        let changed = self
            .delta
            .changed_elements
            .iter()
            .map(|element| &element.id);
        hiding.extend(changed.filter_map(|id| self.nearest_rendered(drawing, id)));

        // A dependency that appeared or disappeared belongs to the rendered
        // edge between its two endpoints - unless both endpoints roll up to
        // the same boundary, which leaves no edge to carry it. Containment
        // changes contribute nothing of their own: an element arriving or
        // leaving is already counted above, and a reparenting shows through
        // the moved element's own entries in the delta.
        let dependencies = self
            .delta
            .added_relations
            .iter()
            .chain(&self.delta.removed_relations)
            .filter(|relation| relation.kind == RelationKind::DependsOn);
        for relation in dependencies {
            let from = self.nearest_rendered(drawing, &relation.from);
            let to = self.nearest_rendered(drawing, &relation.to);
            if let (Some(from), Some(to)) = (from, to)
                && from == to
            {
                hiding.insert(from);
            }
        }

        hiding.retain(|id| self.presence_of_element(id) == Some(Presence::InBoth));
        hiding
    }

    /// The nearest boundary the picture renders at or above the element,
    /// climbing the union's containment one level at a time.
    ///
    /// Each level answers with the box that draws one of its elements: the
    /// element's own when rendered, and the box of its folded chain when that
    /// box is rendered. A chain's box stands at or below every directory it
    /// folds, so the climb stops there before reaching further up.
    fn nearest_rendered(&self, drawing: &Drawing, id: &ElementId) -> Option<ElementId> {
        let mut visited = BTreeSet::new();
        let mut level = BTreeSet::from([id.clone()]);
        while !level.is_empty() {
            if let Some(hit) = level.iter().find_map(|candidate| drawing.box_of(candidate)) {
                return Some(hit.clone());
            }
            let mut above = BTreeSet::new();
            for candidate in level {
                // Visiting each element once ends the climb even if the
                // union's containment closes into a cycle.
                if visited.insert(candidate.clone())
                    && let Some(parents) = self.parents.get(&candidate)
                {
                    above.extend(parents.iter().cloned());
                }
            }
            level = above;
        }
        None
    }
}

/// The boxes a picture draws: the rendered ones, and the folded-away
/// directories each stands for.
struct Drawing<'a> {
    rendered: &'a BTreeSet<ElementId>,
    folded: &'a BTreeMap<ElementId, ElementId>,
}

impl Drawing<'_> {
    /// The rendered box that draws the element: itself when rendered, the box
    /// of its folded chain when that box is rendered, and `None` otherwise.
    fn box_of<'a>(&'a self, id: &'a ElementId) -> Option<&'a ElementId> {
        if self.rendered.contains(id) {
            return Some(id);
        }
        self.folded
            .get(id)
            .filter(|folded_box| self.rendered.contains(*folded_box))
    }
}

/// Where one element or relation stands across the two versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    InBoth,
    OnlyBefore,
    OnlyAfter,
}

impl Presence {
    /// None while neither version holds the thing asked about.
    fn of(in_before: bool, in_after: bool) -> Option<Self> {
        match (in_before, in_after) {
            (true, true) => Some(Self::InBoth),
            (true, false) => Some(Self::OnlyBefore),
            (false, true) => Some(Self::OnlyAfter),
            (false, false) => None,
        }
    }
}

/// How one rendered boundary reads in the comparison picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementChange {
    /// The boundary exists only in the newer version.
    Added,
    /// The boundary exists only in the older version.
    Removed,
    /// The boundary stands in both versions and hides a change inside itself:
    /// something beneath it arrived, left, rewired, or changed - its own kind
    /// or contents included. Neither what is arriving nor what is going
    /// describes it.
    Modified,
}

/// Every element and relation of either version, in one graph.
///
/// Where an id exists in both versions, the union takes the newer element:
/// the comparison reads toward the change, so the picture shows the kind,
/// marks, and fingerprint the project is arriving at - and the place too. An
/// element that survives is drawn where it is arriving, so the union holds
/// the newer version's `Contains` edge alone: a picture nests as a tree, and
/// an element held by the place it left and the place it reached at once is
/// no tree. What the older version made of the move is not lost - the
/// readings still climb from both places, through [`Comparison::parents`].
///
/// A departing element keeps the older version's edges: nothing newer says
/// where it stood.
///
/// A dependency carries every origin that witnessed it in either version,
/// and one nobody witnessed in either version enters with no origin.
fn union_of(before: &ArchitectureGraph, after: &ArchitectureGraph) -> ArchitectureGraph {
    let mut union = ArchitectureGraph::new();
    let surviving_or_arriving = after.elements();
    let departing = before
        .elements()
        .filter(|element| after.element(&element.id).is_none());
    for element in surviving_or_arriving.chain(departing) {
        union
            .add_element(element.clone())
            .expect("each id enters the union once: the after version wins the shared ones");
    }

    let superseded = |relation: &&Relation| {
        relation.kind == RelationKind::Contains && after.element(&relation.to).is_some()
    };
    let relations: BTreeSet<&Relation> = before
        .relations()
        .filter(|relation| !superseded(relation))
        .chain(after.relations())
        .collect();
    for relation in relations {
        let origins: BTreeSet<&DependencyOrigin> = before
            .origins(relation)
            .iter()
            .chain(after.origins(relation))
            .collect();
        if origins.is_empty() {
            union.add_relation(relation.clone()).expect(
                "both endpoints came in with their own version, and the set holds no repeats",
            );
        }
        for origin in origins {
            union
                .record_dependency(relation.from.clone(), relation.to.clone(), origin.clone())
                .expect("both endpoints came in with their own version");
        }
    }
    union
}

/// The containment parents of every contained element, over relations from
/// either version: an element that moved answers with both places it stood.
fn containment_parents<'a>(
    relations: impl Iterator<Item = &'a Relation>,
) -> BTreeMap<ElementId, BTreeSet<ElementId>> {
    let mut parents: BTreeMap<ElementId, BTreeSet<ElementId>> = BTreeMap::new();
    for relation in relations.filter(|relation| relation.kind == RelationKind::Contains) {
        parents
            .entry(relation.to.clone())
            .or_default()
            .insert(relation.from.clone());
    }
    parents
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{
        AnalyzerName, Colour, DeclarationKind, DependencyKind, ElementName, Fingerprint, Mark,
        MarkLabel, PackageName,
    };

    use super::*;

    fn id(path: &str) -> ElementId {
        ElementId::new(path).unwrap()
    }

    /// The name the tree gives the entry at `path`: its last segment.
    fn name_of(path: &str) -> ElementName {
        ElementName::new(path.rsplit('/').next().unwrap()).unwrap()
    }

    fn directory(path: &str) -> Element {
        Element::directory(id(path), name_of(path), BTreeSet::new())
    }

    /// A directory carrying the mark of a Rust package named `package`.
    fn marked(path: &str, package: &str) -> Element {
        let mark = Mark {
            analyzer: AnalyzerName::new("Rust").unwrap(),
            label: MarkLabel::new("rust crate").unwrap(),
            package: PackageName::new(package).unwrap(),
            colour: Colour {
                red: 0xde,
                green: 0xa5,
                blue: 0x84,
            },
        };
        Element::directory(id(path), name_of(path), BTreeSet::from([mark]))
    }

    fn file(path: &str, contents: &[u8]) -> Element {
        Element::file(id(path), name_of(path), Some(Fingerprint::of(contents)))
    }

    /// A file whose contents nobody read.
    fn unread_file(path: &str) -> Element {
        Element::file(id(path), name_of(path), None)
    }

    fn type_in(file: &str, name: &str) -> Element {
        let name = ElementName::new(name).unwrap();
        Element::declaration(
            ElementId::declaration(&id(file), DeclarationKind::Type, &name),
            name,
            DeclarationKind::Type,
            Some(AnalyzerName::new("Rust").unwrap()),
        )
    }

    fn contains(parent: &str, child: &str) -> Relation {
        Relation {
            from: id(parent),
            to: id(child),
            kind: RelationKind::Contains,
        }
    }

    fn depends(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::DependsOn,
        }
    }

    fn origin(kind: DependencyKind) -> DependencyOrigin {
        DependencyOrigin {
            analyzer: AnalyzerName::new("Rust").unwrap(),
            kind,
        }
    }

    fn version_of(elements: Vec<Element>, relations: &[Relation]) -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        for element in elements {
            graph.add_element(element).unwrap();
        }
        for relation in relations {
            graph.add_relation(relation.clone()).unwrap();
        }
        graph
    }

    /// A version made of directories alone.
    fn version(paths: &[&str], relations: &[Relation]) -> ArchitectureGraph {
        version_of(
            paths.iter().map(|path| directory(path)).collect(),
            relations,
        )
    }

    fn rendered(paths: &[&str]) -> BTreeSet<ElementId> {
        paths.iter().map(|path| id(path)).collect()
    }

    fn readings(
        before: &ArchitectureGraph,
        after: &ArchitectureGraph,
        boundaries: &[&str],
    ) -> BTreeMap<ElementId, ElementChange> {
        folded_readings(before, after, boundaries, &[])
    }

    /// Readings of a picture that folds each `(directory, box)` pair's
    /// directory away into the box.
    fn folded_readings(
        before: &ArchitectureGraph,
        after: &ArchitectureGraph,
        boundaries: &[&str],
        folds: &[(&str, &str)],
    ) -> BTreeMap<ElementId, ElementChange> {
        let folded = folds
            .iter()
            .map(|(directory, folded_box)| (id(directory), id(folded_box)))
            .collect();
        Comparison::between(before, after).readings_at(&rendered(boundaries), &folded)
    }

    /// The root holding the chain `crates/app`, which holds `lib.rs` written
    /// with `contents`.
    fn with_chain(contents: &[u8]) -> ArchitectureGraph {
        version_of(
            vec![
                directory("."),
                directory("crates"),
                directory("crates/app"),
                file("crates/app/lib.rs", contents),
            ],
            &[
                contains(".", "crates"),
                contains("crates", "crates/app"),
                contains("crates/app", "crates/app/lib.rs"),
            ],
        )
    }

    const CHAIN_FOLD: (&str, &str) = ("crates", "crates/app");

    #[test]
    fn two_identical_versions_have_an_empty_delta() {
        let tree = version(&[".", "a"], &[contains(".", "a")]);
        assert!(ArchitectureDelta::between(&tree, &tree).is_empty());
    }

    #[test]
    fn an_element_only_in_the_newer_version_counts_as_added() {
        let delta = ArchitectureDelta::between(
            &version(&["."], &[]),
            &version(&[".", "a"], &[contains(".", "a")]),
        );
        assert_eq!(delta.added_elements, [directory("a")]);
        assert!(delta.removed_elements.is_empty());
    }

    #[test]
    fn an_element_only_in_the_older_version_counts_as_removed() {
        let delta = ArchitectureDelta::between(
            &version(&[".", "a"], &[contains(".", "a")]),
            &version(&["."], &[]),
        );
        assert_eq!(delta.removed_elements, [directory("a")]);
        assert!(delta.added_elements.is_empty());
    }

    #[test]
    fn a_relation_only_in_the_newer_version_counts_as_added() {
        let before = version_of(vec![file("a.rs", b"a"), file("b.rs", b"b")], &[]);
        let mut after = before.clone();
        after.add_relation(depends("a.rs", "b.rs")).unwrap();

        let delta = ArchitectureDelta::between(&before, &after);
        assert_eq!(delta.added_relations, [depends("a.rs", "b.rs")]);
    }

    #[test]
    fn the_union_of_two_versions_holds_everything_either_version_holds() {
        let before = version(&[".", "a"], &[contains(".", "a")]);
        let after = version(&[".", "b"], &[contains(".", "b")]);

        let comparison = Comparison::between(&before, &after);
        let union = comparison.union();

        let ids: Vec<&str> = union.elements().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, [".", "a", "b"]);
        let relations: Vec<&Relation> = union.relations().collect();
        assert_eq!(relations, [&contains(".", "a"), &contains(".", "b")]);
    }

    #[test]
    fn a_surviving_directory_enters_the_union_with_its_newer_marks() {
        let before = version_of(vec![marked("a", "acme-engine")], &[]);
        let after = version_of(vec![marked("a", "acme-core")], &[]);

        let comparison = Comparison::between(&before, &after);

        assert_eq!(
            comparison.union().element(&id("a")),
            Some(&marked("a", "acme-core"))
        );
    }

    #[test]
    fn a_directory_whose_marks_differ_is_not_a_changed_element() {
        let before = version_of(vec![marked("a", "acme-engine")], &[]);
        let after = version_of(vec![marked("a", "acme-core")], &[]);

        assert!(ArchitectureDelta::between(&before, &after).is_empty());
        assert!(readings(&before, &after, &["a"]).is_empty());
    }

    #[test]
    fn an_element_only_in_the_newer_version_is_present_only_after() {
        let comparison = Comparison::between(&version(&["a"], &[]), &version(&["a", "b"], &[]));

        assert_eq!(
            comparison.presence_of_element(&id("b")),
            Some(Presence::OnlyAfter)
        );
        assert_eq!(
            comparison.presence_of_element(&id("a")),
            Some(Presence::InBoth)
        );
        assert_eq!(
            Comparison::between(&version(&["a", "b"], &[]), &version(&["a"], &[]))
                .presence_of_element(&id("b")),
            Some(Presence::OnlyBefore)
        );
    }

    #[test]
    fn something_neither_version_holds_has_no_presence() {
        let comparison = Comparison::between(&version(&["a"], &[]), &version(&["a"], &[]));

        assert_eq!(comparison.presence_of_element(&id("elsewhere")), None);
        assert_eq!(comparison.presence_of_relation(&depends("a", "a")), None);
    }

    #[test]
    fn a_dependency_witnessed_by_different_origins_in_the_two_versions_is_one_unchanged_relation() {
        let files = || vec![file("a.rs", b"a"), file("b.rs", b"b")];
        let mut before = version_of(files(), &[]);
        before
            .record_dependency(id("a.rs"), id("b.rs"), origin(DependencyKind::Import))
            .unwrap();
        let mut after = version_of(files(), &[]);
        after
            .record_dependency(id("a.rs"), id("b.rs"), origin(DependencyKind::Declared))
            .unwrap();

        let comparison = Comparison::between(&before, &after);

        assert!(comparison.delta().is_empty());
        assert_eq!(
            comparison.presence_of_relation(&depends("a.rs", "b.rs")),
            Some(Presence::InBoth)
        );
    }

    #[test]
    fn a_dependency_in_the_union_carries_the_origins_of_both_versions() {
        let files = || vec![file("a.rs", b"a"), file("b.rs", b"b")];
        let mut before = version_of(files(), &[]);
        before
            .record_dependency(id("a.rs"), id("b.rs"), origin(DependencyKind::Import))
            .unwrap();
        let mut after = version_of(files(), &[]);
        after
            .record_dependency(id("a.rs"), id("b.rs"), origin(DependencyKind::Declared))
            .unwrap();

        let comparison = Comparison::between(&before, &after);

        assert_eq!(
            comparison.union().origins(&depends("a.rs", "b.rs")),
            &BTreeSet::from([
                origin(DependencyKind::Import),
                origin(DependencyKind::Declared)
            ])
        );
    }

    #[test]
    fn a_dependency_one_version_alone_holds_keeps_its_origins_in_the_union() {
        let before = version_of(vec![file("a.rs", b"a"), file("b.rs", b"b")], &[]);
        let mut after = before.clone();
        after
            .record_dependency(id("a.rs"), id("b.rs"), origin(DependencyKind::Import))
            .unwrap();

        let comparison = Comparison::between(&before, &after);

        assert_eq!(
            comparison.union().origins(&depends("a.rs", "b.rs")),
            &BTreeSet::from([origin(DependencyKind::Import)])
        );
    }

    #[test]
    fn a_dependency_without_origins_survives_into_the_union_without_any() {
        let unwitnessed = version_of(
            vec![file("a.rs", b"a"), file("b.rs", b"b")],
            &[depends("a.rs", "b.rs")],
        );

        let comparison = Comparison::between(&unwitnessed, &unwitnessed);

        assert_eq!(
            comparison.union().relations().collect::<Vec<_>>(),
            [&depends("a.rs", "b.rs")]
        );
        assert!(
            comparison
                .union()
                .origins(&depends("a.rs", "b.rs"))
                .is_empty()
        );
    }

    #[test]
    fn a_rendered_element_that_arrives_reads_as_added() {
        assert_eq!(
            readings(
                &version(&["a"], &[]),
                &version(&["a", "b"], &[]),
                &["a", "b"]
            ),
            BTreeMap::from([(id("b"), ElementChange::Added)])
        );
    }

    #[test]
    fn a_rendered_element_that_goes_reads_as_removed() {
        assert_eq!(
            readings(
                &version(&["a", "b"], &[]),
                &version(&["a"], &[]),
                &["a", "b"]
            ),
            BTreeMap::from([(id("b"), ElementChange::Removed)])
        );
    }

    #[test]
    fn a_closed_boundary_reads_as_modified_when_an_element_appears_inside_it() {
        let before = version(&["."], &[]);
        let after = version(&[".", "a"], &[contains(".", "a")]);

        assert_eq!(
            readings(&before, &after, &["."]),
            BTreeMap::from([(id("."), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_closed_boundary_reads_as_modified_when_an_element_disappears_inside_it() {
        let before = version(&[".", "a"], &[contains(".", "a")]);
        let after = version(&["."], &[]);

        assert_eq!(
            readings(&before, &after, &["."]),
            BTreeMap::from([(id("."), ElementChange::Modified)])
        );
    }

    #[test]
    fn opening_a_boundary_moves_the_reading_onto_the_change_itself() {
        let before = version(&["."], &[]);
        let after = version(&[".", "a"], &[contains(".", "a")]);

        assert_eq!(
            readings(&before, &after, &[".", "a"]),
            BTreeMap::from([(id("a"), ElementChange::Added)])
        );
    }

    #[test]
    fn a_dependency_changing_between_two_rendered_boundaries_leaves_both_unmarked() {
        let structure = [contains("a", "a/lib.rs"), contains("b", "b/lib.rs")];
        let before = version_of(
            vec![
                directory("a"),
                directory("b"),
                file("a/lib.rs", b"a"),
                file("b/lib.rs", b"b"),
            ],
            &structure,
        );
        let mut after = before.clone();
        after.add_relation(depends("a/lib.rs", "b/lib.rs")).unwrap();

        assert!(readings(&before, &after, &["a", "b"]).is_empty());
    }

    #[test]
    fn a_dependency_changing_wholly_inside_one_closed_boundary_reads_as_modified() {
        let structure = [contains("a", "a/x.rs"), contains("a", "a/y.rs")];
        let before = version_of(
            vec![directory("a"), file("a/x.rs", b"x"), file("a/y.rs", b"y")],
            &structure,
        );
        let mut after = before.clone();
        after.add_relation(depends("a/x.rs", "a/y.rs")).unwrap();

        assert_eq!(
            readings(&before, &after, &["a"]),
            BTreeMap::from([(id("a"), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_boundary_on_its_way_out_reads_as_removed_whatever_churns_inside_it() {
        let before = version_of(
            vec![directory("a"), file("a/x.rs", b"x"), file("a/y.rs", b"y")],
            &[
                contains("a", "a/x.rs"),
                contains("a", "a/y.rs"),
                depends("a/x.rs", "a/y.rs"),
            ],
        );
        let after = ArchitectureGraph::new();

        assert_eq!(
            readings(&before, &after, &["a"]),
            BTreeMap::from([(id("a"), ElementChange::Removed)])
        );
    }

    #[test]
    fn two_identical_versions_read_nothing_at_any_rendering() {
        let unchanged = version(&[".", "a"], &[contains(".", "a")]);

        assert!(readings(&unchanged, &unchanged, &["."]).is_empty());
        assert!(readings(&unchanged, &unchanged, &[".", "a"]).is_empty());
    }

    #[test]
    fn a_change_climbs_past_unrendered_boundaries_to_the_nearest_rendered_one() {
        let structure = [
            contains(".", "a"),
            contains("a", "a/src"),
            contains("a/src", "a/src/lib.rs"),
        ];
        let tree = || {
            vec![
                directory("."),
                directory("a"),
                directory("a/src"),
                unread_file("a/src/lib.rs"),
            ]
        };
        let before = version_of(tree(), &structure);
        let mut after = version_of(tree(), &structure);
        after.add_element(type_in("a/src/lib.rs", "X")).unwrap();
        after
            .add_relation(contains("a/src/lib.rs", "a/src/lib.rs#type:X"))
            .unwrap();

        assert_eq!(
            readings(&before, &after, &["."]),
            BTreeMap::from([(id("."), ElementChange::Modified)])
        );
        assert_eq!(
            readings(&before, &after, &[".", "a", "a/src"]),
            BTreeMap::from([(id("a/src"), ElementChange::Modified)])
        );
    }

    #[test]
    fn an_element_whose_fingerprint_changed_reads_as_modified_where_it_is_rendered() {
        let before = version_of(vec![file("a.rs", b"old contents")], &[]);
        let after = version_of(vec![file("a.rs", b"new contents")], &[]);

        assert_eq!(
            readings(&before, &after, &["a.rs"]),
            BTreeMap::from([(id("a.rs"), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_hidden_fingerprint_change_reads_as_modified_on_the_nearest_rendered_ancestor() {
        let structure = [contains("a", "a/lib.rs")];
        let before = version_of(
            vec![directory("a"), file("a/lib.rs", b"old contents")],
            &structure,
        );
        let after = version_of(
            vec![directory("a"), file("a/lib.rs", b"new contents")],
            &structure,
        );

        assert_eq!(
            readings(&before, &after, &["a"]),
            BTreeMap::from([(id("a"), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_fingerprint_appearing_or_disappearing_is_not_a_change() {
        let unread = version_of(vec![unread_file("a.rs")], &[]);
        let read = version_of(vec![file("a.rs", b"contents")], &[]);

        assert!(ArchitectureDelta::between(&unread, &read).is_empty());
        assert!(ArchitectureDelta::between(&read, &unread).is_empty());
    }

    #[test]
    fn a_file_whose_fingerprint_differs_is_a_changed_element_in_its_newer_shape() {
        let delta = ArchitectureDelta::between(
            &version_of(vec![file("a.rs", b"old contents")], &[]),
            &version_of(vec![file("a.rs", b"new contents")], &[]),
        );

        assert!(!delta.is_empty());
        assert_eq!(delta.changed_elements, [file("a.rs", b"new contents")]);
    }

    #[test]
    fn a_directory_becoming_a_file_reads_as_modified() {
        let before = version(&["a"], &[]);
        let after = version_of(vec![file("a", b"contents")], &[]);

        assert_eq!(
            readings(&before, &after, &["a"]),
            BTreeMap::from([(id("a"), ElementChange::Modified)])
        );
    }

    #[test]
    fn an_arriving_boundary_reads_as_added_even_when_churn_hides_inside_it() {
        let before = version(&["."], &[]);
        let after = version_of(
            vec![directory("."), directory("a"), file("a/lib.rs", b"a")],
            &[contains(".", "a"), contains("a", "a/lib.rs")],
        );

        assert_eq!(
            readings(&before, &after, &[".", "a"]),
            BTreeMap::from([(id("a"), ElementChange::Added)])
        );
    }

    #[test]
    fn a_departing_boundary_reads_as_removed_even_when_churn_hides_inside_it() {
        let before = version_of(
            vec![directory("."), directory("a"), file("a/lib.rs", b"a")],
            &[contains(".", "a"), contains("a", "a/lib.rs")],
        );
        let after = version(&["."], &[]);

        assert_eq!(
            readings(&before, &after, &[".", "a"]),
            BTreeMap::from([(id("a"), ElementChange::Removed)])
        );
    }

    #[test]
    fn a_changed_element_drawn_beside_its_parent_marks_itself_alone() {
        let structure = [contains("a", "a/lib.rs")];
        let before = version_of(
            vec![directory("a"), file("a/lib.rs", b"old contents")],
            &structure,
        );
        let after = version_of(
            vec![directory("a"), file("a/lib.rs", b"new contents")],
            &structure,
        );

        assert_eq!(
            readings(&before, &after, &["a", "a/lib.rs"]),
            BTreeMap::from([(id("a/lib.rs"), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_chain_arriving_whole_reads_as_one_added_box_and_leaves_the_box_above_unchanged() {
        assert_eq!(
            folded_readings(
                &version(&["."], &[]),
                &with_chain(b"a"),
                &[".", "crates/app"],
                &[CHAIN_FOLD]
            ),
            BTreeMap::from([(id("crates/app"), ElementChange::Added)])
        );
    }

    #[test]
    fn a_chain_leaving_whole_reads_as_one_removed_box_and_leaves_the_box_above_unchanged() {
        assert_eq!(
            folded_readings(
                &with_chain(b"a"),
                &version(&["."], &[]),
                &[".", "crates/app"],
                &[CHAIN_FOLD]
            ),
            BTreeMap::from([(id("crates/app"), ElementChange::Removed)])
        );
    }

    #[test]
    fn a_file_changed_inside_a_closed_folded_chain_reads_on_the_chain_box_alone() {
        assert_eq!(
            folded_readings(
                &with_chain(b"old contents"),
                &with_chain(b"new contents"),
                &[".", "crates/app"],
                &[CHAIN_FOLD]
            ),
            BTreeMap::from([(id("crates/app"), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_folded_chain_whose_box_is_not_rendered_reads_from_the_nearest_rendered_box_above() {
        assert_eq!(
            folded_readings(
                &version(&["."], &[]),
                &with_chain(b"a"),
                &["."],
                &[CHAIN_FOLD]
            ),
            BTreeMap::from([(id("."), ElementChange::Modified)])
        );
        assert_eq!(
            folded_readings(
                &with_chain(b"old contents"),
                &with_chain(b"new contents"),
                &["."],
                &[CHAIN_FOLD]
            ),
            BTreeMap::from([(id("."), ElementChange::Modified)])
        );
    }

    #[test]
    fn a_dependency_on_a_folded_away_directory_resolves_to_the_box_that_stands_for_it() {
        let before = with_chain(b"a");
        let mut after = with_chain(b"a");
        after
            .add_relation(depends("crates/app/lib.rs", "crates"))
            .unwrap();

        assert_eq!(
            folded_readings(&before, &after, &[".", "crates/app"], &[CHAIN_FOLD]),
            BTreeMap::from([(id("crates/app"), ElementChange::Modified)])
        );
    }
}
