//! Search: a name typed, and the picture opens where it lives.
//!
//! Search reads the whole graph, never the picture. A box standing closed, a
//! declaration switched off and a mark switched off answer all the same: a
//! reader who reads the project as closed boxes still asks for one type by
//! name, and the answer must be that type rather than a shrug.
//!
//! What answers a query:
//!
//! - Every element by its own name: a directory or a file by its name on
//!   disk, the root like any other directory, and a declaration by the name
//!   its source gives it.
//! - A directory by each of its marks, by the mark's package name and by its
//!   label alike: "acme-engine" and "rust crate" both find the directory the
//!   mark stands on.
//!
//! An element answers once, with the best any of its names manages, and its
//! [`Hit`] says what answered: the element's own name, or which mark. Where
//! the element's own name answers as directly as a mark, the name answers.
//!
//! A query matches a name whose letters it holds in order, gaps allowed, in
//! either case. The ranking follows how directly the name answers: the name
//! typed in full, then a name beginning with the query, then a name whose
//! words begin with its letters, then a name merely holding them somewhere.
//! Ties go to the shorter answering name, which is the narrower answer, and
//! then to the id, so the same query always answers the same way. An empty
//! query asks nothing, and so finds nothing.
//!
//! Revealing a hit ([`Cut::reveal`]) makes the picture show it:
//!
//! - Every boundary above the target opens, as opening one box after another
//!   does. A boundary the reader closed opens again: the search is the later
//!   question, and the later question wins.
//! - What hides the target switches on: the switch of a declaration that is
//!   switched off, and for a hit a mark answered, that mark's switch. Nothing
//!   else switches on.
//! - A scope the target lies outside drops, because a scoped picture has no
//!   box to put it in. A scope holding the target stands.
//!
//! The picture cut after revealing draws the hit as a box of its own - or,
//! for a folded-away directory, as the folded box that stands for it - and
//! [`BoundaryView::box_showing`] names that box.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::iter;

use cutaway_architecture::{ArchitectureGraph, Element, ElementId, Mark, RelationKind};

use crate::{
    BoundaryView, Cut, Folding, LensError, Scoped, Setting, Switch, ancestors, contained_children,
    containment_parents,
};

/// One element answering a query, and what of it answered. Only [`find`]
/// makes one, so a hit a mark answered names a mark the element carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    id: ElementId,
    answered_by: AnsweredBy,
}

impl Hit {
    /// The element that answered.
    #[must_use]
    pub fn id(&self) -> &ElementId {
        &self.id
    }

    /// What of the element answered.
    #[must_use]
    pub fn answered_by(&self) -> &AnsweredBy {
        &self.answered_by
    }
}

/// What of an element answered a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnsweredBy {
    /// The element's own name.
    Name,
    /// One mark of the directory, by its package name or by its label.
    Mark(Mark),
}

/// The elements of a graph answering a query, the most direct answer first.
/// Every answering element is a hit; how many of them to show is the
/// reader's decision.
#[must_use]
pub fn find(graph: &ArchitectureGraph, query: &str) -> Vec<Hit> {
    let Some(query) = Query::parse(query) else {
        return Vec::new();
    };
    let mut ranked: Vec<(Answer<'_>, &ElementId)> = graph
        .elements()
        .filter_map(|element| Some((Answer::best(element, &query)?, &element.id)))
        .collect();
    ranked.sort_by(|(left, left_id), (right, right_id)| {
        left.rank()
            .cmp(&right.rank())
            .then_with(|| left_id.cmp(right_id))
    });
    ranked
        .into_iter()
        .map(|(answer, id)| Hit {
            id: id.clone(),
            answered_by: match answer.source {
                Source::Name => AnsweredBy::Name,
                Source::Mark(mark) => AnsweredBy::Mark(mark.clone()),
            },
        })
        .collect()
}

impl Cut {
    /// Makes the picture show one hit of a search over `graph`: every
    /// boundary above it opens, its own switch and the switch of the mark
    /// that answered switch on, and a scope it lies outside drops. A hit
    /// naming an element the graph does not hold reveals nothing, as an open
    /// flag naming one opens nothing. Fails where the containment of the
    /// graph is not a tree, as [`crate::boundary_view`] does.
    pub fn reveal(&mut self, graph: &ArchitectureGraph, hit: &Hit) -> Result<(), LensError> {
        let Some(target) = graph.element(&hit.id) else {
            return Ok(());
        };
        let parents = containment_parents(graph)?;
        if let Some(scope) = &self.scope {
            let children = contained_children(graph);
            let folding = Folding::of(graph, &parents, &children);
            let outside = Scoped::of(graph, &folding, Some(scope), &[])
                .is_some_and(|scoped| !scoped.holds(&target.id));
            if outside {
                self.scope = None;
            }
        }
        self.open.extend(ancestors(&parents, &target.id));
        if let Some(switch) = Switch::of_element(target) {
            self.set(switch, Setting::On);
        }
        if let AnsweredBy::Mark(mark) = &hit.answered_by {
            self.set(Switch::of_mark(mark), Setting::On);
        }
        Ok(())
    }
}

impl BoundaryView {
    /// The drawn box one element of `graph`, the architecture this view was
    /// cut from, shows as: the element itself where it draws, the box of its
    /// chain for a folded-away directory, and otherwise the nearest drawn box
    /// above it. None where nothing above it draws, as above the scope of a
    /// scoped picture.
    #[must_use]
    pub fn box_showing(&self, graph: &ArchitectureGraph, id: &ElementId) -> Option<ElementId> {
        let parents: BTreeMap<&ElementId, &ElementId> = graph
            .relations()
            .filter(|relation| relation.kind == RelationKind::Contains)
            .map(|relation| (&relation.to, &relation.from))
            .collect();
        // The view proves the containment of the graph it was cut from a
        // tree; the seen set bounds the walk over any other graph.
        let mut seen = BTreeSet::new();
        let mut current = Some(id);
        while let Some(id) = current {
            if !seen.insert(id) {
                return None;
            }
            let standing = self.folded.get(id).unwrap_or(id);
            if self.graph.element(standing).is_some() {
                return Some(standing.clone());
            }
            current = parents.get(id).copied();
        }
        None
    }
}

/// What of an element a query reads.
#[derive(Clone, Copy)]
enum Source<'e> {
    Name,
    Mark(&'e Mark),
}

/// How one name of an element answers a query.
#[derive(Clone, Copy)]
struct Answer<'e> {
    quality: Quality,
    /// The length of the answering name, in letters.
    length: usize,
    source: Source<'e>,
}

impl<'e> Answer<'e> {
    /// The best answer any name of one element gives, and None when none
    /// answers. Of two equal answers the earlier stands, and the element's
    /// own name comes before its marks.
    fn best(element: &'e Element, query: &Query) -> Option<Self> {
        let marks = element.marks().iter().flat_map(|mark| {
            [mark.package.as_str(), mark.label.as_str()].map(|name| (Source::Mark(mark), name))
        });
        iter::once((Source::Name, element.name().as_str()))
            .chain(marks)
            .filter_map(|(source, name)| {
                Some(Self {
                    quality: query.quality(name)?,
                    length: name.chars().count(),
                    source,
                })
            })
            .reduce(|best, next| {
                if next.rank() < best.rank() {
                    next
                } else {
                    best
                }
            })
    }

    /// The order answers rank in, the most direct first.
    fn rank(&self) -> (Reverse<Quality>, usize) {
        (Reverse(self.quality), self.length)
    }
}

/// How directly a name answers a query. The order is the ranking: the
/// greater quality answers more directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Quality {
    /// The name holds the letters of the query in order, anything between
    /// them.
    Scattered,
    /// Every letter of the query starts a word of the name.
    WordBoundary,
    /// The name begins with the query.
    Prefix,
    /// The name is the query.
    Exact,
}

/// A query as matching reads it: its letters folded to lower case, at least
/// one of them.
struct Query(Vec<char>);

impl Query {
    /// None for an empty query, which asks nothing.
    fn parse(text: &str) -> Option<Self> {
        let letters: Vec<char> = text.chars().map(folded).collect();
        (!letters.is_empty()).then_some(Self(letters))
    }

    /// How well one name answers the query, and None when it does not
    /// answer at all.
    fn quality(&self, name: &str) -> Option<Quality> {
        let name = Name::of(name);
        if name.letters == self.0 {
            return Some(Quality::Exact);
        }
        if name.letters.starts_with(&self.0) {
            return Some(Quality::Prefix);
        }
        if !name.holds(&self.0, Landing::Anywhere) {
            return None;
        }
        if name.holds(&self.0, Landing::AtWordStarts) {
            Some(Quality::WordBoundary)
        } else {
            Some(Quality::Scattered)
        }
    }
}

/// Where the letters of a query may land in a name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Landing {
    Anywhere,
    /// Only where a word of the name begins.
    AtWordStarts,
}

/// One name, ready to match: every letter folded to lower case, and where
/// the words of the name begin.
struct Name {
    letters: Vec<char>,
    word_start: Vec<bool>,
}

impl Name {
    fn of(name: &str) -> Self {
        Self {
            letters: name.chars().map(folded).collect(),
            word_start: word_starts(name),
        }
    }

    /// Whether the letters of the query appear in order among the positions
    /// the landing admits. Taking the earliest admissible position for every
    /// letter never loses a later one, so a single greedy pass decides it.
    fn holds(&self, query: &[char], landing: Landing) -> bool {
        let mut wanted = query.iter().peekable();
        for (position, letter) in self.letters.iter().enumerate() {
            let Some(want) = wanted.peek() else {
                return true;
            };
            if landing == Landing::AtWordStarts && !self.word_start[position] {
                continue;
            }
            if letter == *want {
                wanted.next();
            }
        }
        wanted.peek().is_none()
    }
}

/// Where the words of a name begin: its first letter, every letter behind a
/// separator, and every capital that follows a lower-case letter. Sources
/// write names both ways - `source_analyzer` and `SourceAnalyzer` - and a
/// reader types the initials of either.
fn word_starts(name: &str) -> Vec<bool> {
    let mut starts = Vec::new();
    let mut previous: Option<char> = None;
    for character in name.chars() {
        let start = character.is_alphanumeric()
            && match previous {
                None => true,
                Some(before) => {
                    !before.is_alphanumeric() || (character.is_uppercase() && before.is_lowercase())
                }
            };
        starts.push(start);
        previous = Some(character);
    }
    starts
}

/// One letter as matching reads it. A letter whose lower case spells more
/// than one letter keeps its first: search compares names, not text.
fn folded(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{
        AnalyzerName, Colour, DeclarationKind, ElementName, MarkLabel, PackageName, Relation,
    };

    use super::*;
    use crate::{ResultKind, Switchboard, boundary_view};

    const RUST: &str = "Rust";
    const TYPESCRIPT: &str = "TypeScript";
    const CONFIG: &str = "crates/engine/src/lib.rs#type:Config";
    const LOAD: &str = "crates/engine/src/lib.rs#function:Config::load";

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn name(text: &str) -> ElementName {
        ElementName::new(text).unwrap()
    }

    fn analyzer(text: &str) -> AnalyzerName {
        AnalyzerName::new(text).unwrap()
    }

    fn mark(analyzer_name: &str, label: &str, package: &str) -> Mark {
        Mark {
            analyzer: analyzer(analyzer_name),
            label: MarkLabel::new(label).unwrap(),
            package: PackageName::new(package).unwrap(),
            colour: Colour {
                red: 0,
                green: 0,
                blue: 0,
            },
        }
    }

    fn rust_crate() -> Mark {
        mark(RUST, "rust crate", "acme-engine")
    }

    fn npm_package() -> Mark {
        mark(TYPESCRIPT, "npm package", "engine-web")
    }

    fn switch(analyzer_name: &str, kind: ResultKind) -> Switch {
        Switch {
            analyzer: analyzer(analyzer_name),
            kind,
        }
    }

    fn root() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                ElementId::root(),
                name("acme"),
                BTreeSet::new(),
            ))
            .unwrap();
        graph
    }

    fn add_inside(graph: &mut ArchitectureGraph, parent: &str, element: Element) {
        let child = element.id.clone();
        graph.add_element(element).unwrap();
        graph
            .add_relation(Relation {
                from: id(parent),
                to: child,
                kind: RelationKind::Contains,
            })
            .unwrap();
    }

    /// The last segment of a path.
    fn segment(path: &str) -> ElementName {
        name(path.rsplit('/').next().unwrap())
    }

    fn add_directory<const N: usize>(
        graph: &mut ArchitectureGraph,
        parent: &str,
        path: &str,
        marks: [Mark; N],
    ) {
        add_inside(
            graph,
            parent,
            Element::directory(id(path), segment(path), BTreeSet::from(marks)),
        );
    }

    fn add_file(graph: &mut ArchitectureGraph, parent: &str, path: &str) {
        add_inside(graph, parent, Element::file(id(path), segment(path), None));
    }

    fn add_declaration(
        graph: &mut ArchitectureGraph,
        parent: &str,
        text: &str,
        kind: DeclarationKind,
    ) {
        let declared = text.split_once(':').unwrap().1;
        add_inside(
            graph,
            parent,
            Element::declaration(id(text), name(declared), kind, Some(analyzer(RUST))),
        );
    }

    /// acme, the root ⊃ {
    ///   crates ⊃ crates/engine ⊃ {
    ///     crates/engine/Cargo.toml,
    ///     crates/engine/src ⊃ {
    ///       crates/engine/src/lib.rs ⊃ type `Config` ⊃ function `Config::load`,
    ///       crates/engine/src/main.rs}},
    ///   docs ⊃ docs/guide.md}
    ///
    /// crates/engine carries a rust crate acme-engine and an npm package
    /// engine-web, and crates holds it alone, so the two fold into one box.
    fn fixture() -> ArchitectureGraph {
        let mut graph = root();
        add_directory(&mut graph, ".", "crates", []);
        add_directory(
            &mut graph,
            "crates",
            "crates/engine",
            [rust_crate(), npm_package()],
        );
        add_file(&mut graph, "crates/engine", "crates/engine/Cargo.toml");
        add_directory(&mut graph, "crates/engine", "crates/engine/src", []);
        add_file(&mut graph, "crates/engine/src", "crates/engine/src/lib.rs");
        add_declaration(
            &mut graph,
            "crates/engine/src/lib.rs",
            CONFIG,
            DeclarationKind::Type,
        );
        add_declaration(&mut graph, CONFIG, LOAD, DeclarationKind::Function);
        add_file(&mut graph, "crates/engine/src", "crates/engine/src/main.rs");
        add_directory(&mut graph, ".", "docs", []);
        add_file(&mut graph, "docs", "docs/guide.md");
        graph
    }

    /// A graph holding the root and one file in it per name.
    fn files<const N: usize>(paths: [&str; N]) -> ArchitectureGraph {
        let mut graph = root();
        for path in paths {
            add_file(&mut graph, ".", path);
        }
        graph
    }

    fn quality(name: &str, query: &str) -> Option<Quality> {
        Query::parse(query)?.quality(name)
    }

    fn found(graph: &ArchitectureGraph, query: &str) -> Vec<ElementId> {
        find(graph, query)
            .into_iter()
            .map(|hit| hit.id().clone())
            .collect()
    }

    /// The best hit of a query.
    fn first(graph: &ArchitectureGraph, query: &str) -> Hit {
        find(graph, query).into_iter().next().unwrap()
    }

    /// A cut showing nothing but the closed root box.
    fn closed() -> Cut {
        Cut {
            open: BTreeSet::new(),
            ..Cut::whole()
        }
    }

    /// A closed cut with every switch the graph offers off.
    fn all_off(graph: &ArchitectureGraph) -> Cut {
        let board = Switchboard::of(graph);
        let mut cut = closed();
        for analyzer in board.analyzers() {
            cut.set_analyzer(&board, analyzer, Setting::Off);
        }
        cut
    }

    fn scoped(scope: &str) -> Cut {
        let mut cut = closed();
        cut.focus(Some(id(scope)));
        cut
    }

    fn revealed(graph: &ArchitectureGraph, mut cut: Cut, hit: &Hit) -> Cut {
        cut.reveal(graph, hit).unwrap();
        cut
    }

    #[test]
    fn a_query_matches_a_name_holding_its_letters_in_order() {
        assert_eq!(quality("SourceTree", "srtr"), Some(Quality::Scattered));
    }

    #[test]
    fn a_query_whose_letters_are_out_of_order_matches_nothing() {
        assert_eq!(quality("SourceTree", "treesource"), None);
    }

    #[test]
    fn matching_ignores_the_case_of_the_name_and_of_the_query() {
        assert_eq!(quality("SourceTree", "SOURCETREE"), Some(Quality::Exact));
        assert_eq!(quality("sourcetree", "SourceTree"), Some(Quality::Exact));
    }

    #[test]
    fn an_empty_query_finds_nothing() {
        assert!(find(&fixture(), "").is_empty());
    }

    #[test]
    fn an_exact_name_outranks_a_prefix() {
        assert!(quality("plan", "plan") > quality("planning", "plan"));
    }

    #[test]
    fn a_prefix_outranks_a_word_boundary_match() {
        assert!(quality("planning", "plan") > quality("plan_and_note", "pan"));
    }

    #[test]
    fn a_word_boundary_match_outranks_a_scattered_one() {
        assert!(quality("source_tree", "st") > quality("constant", "st"));
    }

    #[test]
    fn the_initials_of_a_camel_case_name_are_word_boundaries_too() {
        assert_eq!(quality("SourceTree", "st"), Some(Quality::WordBoundary));
    }

    #[test]
    fn a_path_separator_starts_a_word() {
        assert_eq!(
            quality("ports::source_tree", "pst"),
            Some(Quality::WordBoundary)
        );
    }

    #[test]
    fn the_most_direct_answer_comes_first() {
        let mut graph = files(["source_tree.rs"]);
        add_declaration(
            &mut graph,
            "source_tree.rs",
            "source_tree.rs#type:SourceTree",
            DeclarationKind::Type,
        );
        assert_eq!(
            found(&graph, "sourcetree"),
            [id("source_tree.rs#type:SourceTree"), id("source_tree.rs")]
        );
    }

    #[test]
    fn equally_direct_answers_rank_the_shorter_name_first() {
        let graph = files(["a_planning_of_notes", "b_planning"]);
        assert_eq!(
            found(&graph, "planning"),
            [id("b_planning"), id("a_planning_of_notes")]
        );
    }

    #[test]
    fn equally_direct_answers_of_one_length_rank_by_id() {
        let mut graph = root();
        for directory in ["b", "a"] {
            add_directory(&mut graph, ".", directory, []);
            add_file(&mut graph, directory, &format!("{directory}/plan.rs"));
        }
        assert_eq!(found(&graph, "plan.rs"), [id("a/plan.rs"), id("b/plan.rs")]);
    }

    #[test]
    fn every_answering_element_is_a_hit() {
        let mut graph = root();
        for number in 0..40 {
            add_file(&mut graph, ".", &format!("planner{number}.rs"));
        }
        assert_eq!(find(&graph, "plan").len(), 40);
    }

    #[test]
    fn the_root_answers_like_any_other_directory() {
        assert_eq!(
            first(&fixture(), "acme"),
            Hit {
                id: ElementId::root(),
                answered_by: AnsweredBy::Name
            }
        );
    }

    #[test]
    fn a_directory_is_found_by_its_name_on_disk() {
        assert_eq!(
            first(&fixture(), "src"),
            Hit {
                id: id("crates/engine/src"),
                answered_by: AnsweredBy::Name
            }
        );
    }

    #[test]
    fn a_directory_is_found_by_the_package_name_of_a_mark() {
        assert_eq!(first(&fixture(), "acme-engine").id(), &id("crates/engine"));
    }

    #[test]
    fn a_directory_is_found_by_the_label_of_a_mark() {
        assert_eq!(first(&fixture(), "rust crate").id(), &id("crates/engine"));
    }

    #[test]
    fn a_file_is_found_by_its_name() {
        assert_eq!(first(&fixture(), "guide.md").id(), &id("docs/guide.md"));
    }

    #[test]
    fn a_declaration_is_found_by_its_name() {
        assert_eq!(first(&fixture(), "Config::load").id(), &id(LOAD));
    }

    #[test]
    fn a_directory_with_two_marks_answers_for_both() {
        assert_eq!(first(&fixture(), "acme-engine").id(), &id("crates/engine"));
        assert_eq!(first(&fixture(), "engine-web").id(), &id("crates/engine"));
    }

    #[test]
    fn a_hit_says_which_mark_answered() {
        assert_eq!(
            first(&fixture(), "acme-engine").answered_by(),
            &AnsweredBy::Mark(rust_crate())
        );
        assert_eq!(
            first(&fixture(), "npm package").answered_by(),
            &AnsweredBy::Mark(npm_package())
        );
    }

    #[test]
    fn an_element_answers_once_with_the_best_of_its_names() {
        let hits = find(&fixture(), "engine");
        let engine: Vec<_> = hits
            .iter()
            .filter(|hit| hit.id() == &id("crates/engine"))
            .collect();
        assert_eq!(
            engine,
            [&Hit {
                id: id("crates/engine"),
                answered_by: AnsweredBy::Name
            }],
            "the name on disk is the query typed in full, and its marks answer less directly"
        );
    }

    #[test]
    fn revealing_opens_every_boundary_above_the_target() {
        let graph = fixture();
        let cut = revealed(&graph, closed(), &first(&graph, "Config::load"));

        assert_eq!(
            cut.open,
            BTreeSet::from([
                ElementId::root(),
                id("crates"),
                id("crates/engine"),
                id("crates/engine/src"),
                id("crates/engine/src/lib.rs"),
                id(CONFIG),
            ])
        );
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(view.box_showing(&graph, &id(LOAD)), Some(id(LOAD)));
    }

    #[test]
    fn revealing_a_switched_off_declaration_switches_its_kind_on_and_nothing_else() {
        let graph = fixture();
        let before = all_off(&graph);
        let cut = revealed(&graph, before.clone(), &first(&graph, "Config"));

        let mut expected = before.off;
        expected.remove(&switch(RUST, ResultKind::Types));
        assert_eq!(cut.off, expected);
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(view.box_showing(&graph, &id(CONFIG)), Some(id(CONFIG)));
    }

    #[test]
    fn revealing_a_hit_that_answered_by_a_switched_off_mark_switches_that_mark_on() {
        let graph = fixture();
        let before = all_off(&graph);
        let cut = revealed(&graph, before.clone(), &first(&graph, "npm package"));

        let mut expected = before.off;
        expected.remove(&switch(TYPESCRIPT, ResultKind::Marks));
        assert_eq!(cut.off, expected);
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(
            view.graph.element(&id("crates/engine")).unwrap().marks(),
            &BTreeSet::from([npm_package()])
        );
    }

    #[test]
    fn revealing_a_directory_found_by_its_name_switches_none_of_its_marks_on() {
        let graph = fixture();
        let before = all_off(&graph);
        let cut = revealed(&graph, before.clone(), &first(&graph, "engine"));

        assert_eq!(cut.off, before.off);
    }

    #[test]
    fn revealing_a_target_outside_the_scope_drops_the_scope() {
        let graph = fixture();
        let cut = revealed(&graph, scoped("docs"), &first(&graph, "Config"));

        assert_eq!(cut.scope, None);
    }

    #[test]
    fn revealing_a_target_inside_the_scope_keeps_the_scope() {
        let graph = fixture();
        let cut = revealed(&graph, scoped("crates"), &first(&graph, "main.rs"));

        assert_eq!(cut.scope, Some(id("crates")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(
            view.box_showing(&graph, &id("crates/engine/src/main.rs")),
            Some(id("crates/engine/src/main.rs"))
        );
    }

    #[test]
    fn a_hit_the_graph_does_not_hold_reveals_nothing() {
        let mut later = fixture();
        add_file(&mut later, "docs", "docs/later.md");
        let hit = first(&later, "later.md");

        let before = all_off(&fixture());
        let cut = revealed(&fixture(), before.clone(), &hit);
        assert_eq!(cut, before);
    }

    #[test]
    fn a_hit_on_an_upper_directory_of_a_folded_chain_shows_as_the_folded_box() {
        let graph = fixture();
        let hit = first(&graph, "crates");
        assert_eq!(hit.id(), &id("crates"));

        let cut = revealed(&graph, closed(), &hit);
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(
            view.box_showing(&graph, &id("crates")),
            Some(id("crates/engine"))
        );
    }

    #[test]
    fn an_element_under_a_closed_box_shows_as_that_box() {
        let graph = fixture();
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert_eq!(
            view.box_showing(&graph, &id("crates/engine/src/lib.rs")),
            Some(id("crates/engine"))
        );
    }

    #[test]
    fn an_element_above_every_drawn_box_shows_as_none() {
        let graph = fixture();
        let view = boundary_view(&graph, &scoped("docs")).unwrap();

        assert_eq!(view.box_showing(&graph, &ElementId::root()), None);
    }
}
