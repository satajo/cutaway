//! What a box on the canvas says.
//!
//! A box names one element by the name the view gives it: a directory or a
//! file as it is named on disk, a folded chain of directories by all of its
//! segments (`crates/app/`), and a declaration by the name its source gives
//! it. A directory's name ends in a slash, so a directory reads as one
//! wherever its name is written, in a box, a panel or a search result. A kind glyph in front of a leaf says what the element is, so a
//! function never reads like a type; a frame needs no glyph, because its
//! form already says that it holds other boxes. A closed directory is drawn
//! as a small open one and carries no glyph either: it writes after its
//! name the number of files opening it would reveal, at any depth, so the
//! reader sees where there is much to explore before opening anything.
//!
//! A declaration inside a declaration drops the part of its name the frame
//! around it already spells, so the method `Config::new` inside the type
//! `Config` reads as `new`. A directory or a file keeps its name whole
//! wherever it stands: the tree names it, and `config.go` inside `config/`
//! is `config.go`. The panels still name every box in full; only the
//! picture shortens.
//!
//! A plan renames elements, and a name is what the reader recognises a box
//! by: a renamed box therefore reads "old » new" wherever its name paints,
//! in a box and in the panel alike. The rename enters here, once, rather
//! than at each of the places that write a name.
//!
//! A box writes each of its marks as the mark's label alone, "alpha package",
//! in the colour its analyzer gives it; a text beside the picture adds the
//! package, "alpha package acme-engine". Label and colour come with the mark,
//! so nothing here knows which ecosystem stated it.
//!
//! Layout measures the label the canvas paints, so both ask this module and
//! no box is ever too narrow for its text.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{ArchitectureGraph, Element, ElementId, ElementKind, Mark};
use cutaway_planning::{ModificationKind, Plan};
use eframe::egui::Color32;

use crate::focus::Containment;
use crate::glyph;
use crate::layout::FileCounts;

/// The text of one box: the name, what the box writes beside it, and the
/// marks the box carries.
pub(crate) struct Label {
    pub(crate) name: String,
    pub(crate) aside: Aside,
    /// The labels of the box's marks, in the order their row reads from
    /// left to right. Empty for a box without marks.
    pub(crate) marks: Vec<MarkTag>,
}

/// One mark as a box writes it in its top right corner: the kind of mark,
/// "alpha package", in the mark's colour. The package it names stays with
/// the panel, which has the room for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkTag {
    pub(crate) text: String,
    pub(crate) ink: Color32,
}

impl MarkTag {
    fn of(mark: &Mark) -> Self {
        Self {
            text: mark.label.to_string(),
            ink: mark_ink(mark),
        }
    }
}

/// What a box writes beside its name besides the name itself: a kind glyph
/// in front of it, or a file count after it, never both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aside {
    /// A frame, whose form already says what it is, and a closed directory
    /// of labels built without counts.
    Nothing,
    /// The kind glyph in front of the name of a closed box that is no
    /// directory.
    Glyph(&'static str),
    /// The files opening a closed directory would reveal, after its name.
    Count(FileCount),
}

impl Aside {
    pub(crate) fn glyph(self) -> Option<&'static str> {
        match self {
            Self::Glyph(glyph) => Some(glyph),
            Self::Nothing | Self::Count(_) => None,
        }
    }

    pub(crate) fn count(self) -> Option<FileCount> {
        match self {
            Self::Count(count) => Some(count),
            Self::Nothing | Self::Glyph(_) => None,
        }
    }
}

/// The number of files beneath a closed directory, at any depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileCount(pub(crate) usize);

impl FileCount {
    /// The count as a box writes it: "0 files", "1 file", "214 files".
    pub(crate) fn words(self) -> String {
        match self.0 {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        }
    }
}

impl Label {
    /// Glyph and name as one string: the text a frame header or a summary
    /// writes, which leaves out the file count.
    pub(crate) fn text(&self) -> String {
        match self.aside.glyph() {
            Some(glyph) => format!("{glyph} {}", self.name),
            None => self.name.clone(),
        }
    }
}

/// The new names a plan gives elements, by the element each renames.
#[derive(Debug, Default)]
pub(crate) struct Renames(BTreeMap<ElementId, String>);

/// No rename at all: what labels read by when nothing feeds them a plan.
static NONE: Renames = Renames(BTreeMap::new());

impl Renames {
    pub(crate) fn of(plan: &Plan) -> Self {
        Self(
            plan.modifications()
                .filter_map(|modification| match &modification.kind {
                    ModificationKind::Rename { to } => {
                        Some((modification.subject.clone(), to.to_string()))
                    }
                    _ => None,
                })
                .collect(),
        )
    }

    fn new_name(&self, id: &ElementId) -> Option<&str> {
        self.0.get(id).map(String::as_str)
    }
}

/// One mark as a text beside the picture writes it: the kind of mark and
/// the package it names, "alpha package acme-engine".
pub(crate) fn mark_text(mark: &Mark) -> String {
    format!("{} {}", mark.label, mark.package)
}

/// The colour a mark is written in.
pub(crate) fn mark_ink(mark: &Mark) -> Color32 {
    Color32::from_rgb(mark.colour.red, mark.colour.green, mark.colour.blue)
}

/// The labels of one graph: a view, whose names are the names its boxes draw
/// with, or a whole architecture, whose names are the elements' own. A name
/// reads against the frame around it, so the containment resolves once and
/// every box then answers directly.
pub(crate) struct Labels<'a> {
    graph: &'a ArchitectureGraph,
    containment: Cow<'a, Containment>,
    renames: &'a Renames,
    /// The files beneath each element, for the picture's closed
    /// directories. A text beside the picture writes no count and leaves
    /// this empty.
    counts: Option<&'a FileCounts>,
}

impl<'a> Labels<'a> {
    /// The labels of a graph read as the sources name it.
    pub(crate) fn of(graph: &'a ArchitectureGraph) -> Self {
        Self::renaming(graph, &NONE)
    }

    /// The labels of a graph with a plan's renames written into them.
    pub(crate) fn renaming(graph: &'a ArchitectureGraph, renames: &'a Renames) -> Self {
        Self {
            graph,
            containment: Cow::Owned(Containment::of(graph)),
            renames,
            counts: None,
        }
    }

    /// The same labels over a containment the caller already resolved for
    /// this very graph. A picture asks for its labels every frame and its
    /// containment stands between rebuilds, so the labels borrow it instead
    /// of walking the graph again.
    pub(crate) fn over(
        graph: &'a ArchitectureGraph,
        containment: &'a Containment,
        renames: &'a Renames,
    ) -> Self {
        Self {
            graph,
            containment: Cow::Borrowed(containment),
            renames,
            counts: None,
        }
    }

    /// The same labels with the files beneath each element written on the
    /// closed directories. The counts must come from a graph that holds
    /// every element these labels name.
    pub(crate) fn counting(self, counts: &'a FileCounts) -> Self {
        Self {
            counts: Some(counts),
            ..self
        }
    }

    /// The label of a box as it is drawn: a frame writes its name alone,
    /// because the box around its children already says what it is; a leaf
    /// writes its closed label.
    pub(crate) fn label(&self, id: &ElementId) -> Label {
        if self.containment.is_frame(id) {
            return Label {
                name: self.name(id),
                aside: Aside::Nothing,
                marks: self.marks(id),
            };
        }
        self.closed(id)
    }

    /// The label of a box drawn closed, whether or not it is open now. A
    /// directory writes the number of files opening it would reveal, and
    /// no glyph: a closed directory is drawn as a small open one, and its
    /// name stands where it stays when the directory opens. Every other
    /// kind writes its glyph in front of its name.
    pub(crate) fn closed(&self, id: &ElementId) -> Label {
        let aside = match self.graph.element(id).map(Element::kind) {
            Some(ElementKind::Directory) => self.count(id).map_or(Aside::Nothing, Aside::Count),
            Some(kind) => Aside::Glyph(kind_symbol(kind)),
            None => Aside::Nothing,
        };
        Label {
            name: self.name(id),
            aside,
            marks: self.marks(id),
        }
    }

    /// The files beneath an element, where these labels were given counts.
    fn count(&self, id: &ElementId) -> Option<FileCount> {
        self.counts.map(|counts| {
            FileCount(
                counts.beneath(id).expect(
                    "the counts come from a graph that holds every element these labels name",
                ),
            )
        })
    }

    /// The marks a box writes, in the order the element holds them, which
    /// is the same in every run.
    fn marks(&self, id: &ElementId) -> Vec<MarkTag> {
        self.graph
            .element(id)
            .into_iter()
            .flat_map(Element::marks)
            .map(MarkTag::of)
            .collect()
    }

    /// The name a text beside the picture gives an element: the whole name,
    /// nothing shortened, because only a box is short of room. A renamed
    /// element reads "old » new", because the reader knows it by the name
    /// the sources carry and must see what it becomes.
    pub(crate) fn qualified(&self, id: &ElementId) -> String {
        self.renamed(id, self.source_name(id))
    }

    /// The names the rows of one list carry. Rows stand side by side, so
    /// two elements that read alike read as one entry: the list asks for
    /// all of its names at once and gets them told apart.
    pub(crate) fn distinct<'b>(&self, ids: impl IntoIterator<Item = &'b ElementId>) -> Distinct {
        // The same element may fill several rows of one list; it is one
        // name, and a name never has to stand apart from itself.
        let subjects: BTreeSet<&ElementId> = ids.into_iter().collect();
        let entries: Vec<Entry> = subjects
            .into_iter()
            .map(|id| Entry {
                id: id.clone(),
                name: self.step(id),
                above: self.above(id),
            })
            .collect();
        Distinct {
            names: distinguish(&entries),
        }
    }

    /// The boxes above the one a name speaks of, nearest first. The root
    /// holds the whole repository and therefore tells nothing apart; it
    /// stays out.
    fn above(&self, id: &ElementId) -> Vec<Step> {
        let root = ElementId::root();
        let mut names = Vec::new();
        // Containment is a tree, but a walk that trusts that and meets a
        // cycle never ends; the seen set bounds it.
        let mut seen = BTreeSet::new();
        let mut current = self.containment.parent(id);
        while let Some(frame) = current {
            if !seen.insert(frame) {
                break;
            }
            if *frame != root {
                names.push(self.step(frame));
            }
            current = self.containment.parent(frame);
        }
        names
    }

    /// An element as one step of a path. A renamed directory reads "old »
    /// new", and a name joined straight onto that would read as part of the
    /// new name: it stands apart by the container step instead.
    fn step(&self, id: &ElementId) -> Step {
        let joint = match self.graph.element(id) {
            Some(element) if self.renames.new_name(id).is_none() => Joint::of(element.kind()),
            _ => Joint::Container,
        };
        Step {
            name: self.qualified(id),
            joint,
        }
    }

    /// The name a box paints: a declaration inside a declaration drops the
    /// part its frame spells, and everything else stands whole. The part
    /// dropped is the one the sources spell, so a frame the plan renames
    /// leaves the names inside it as short as they were.
    fn name(&self, id: &ElementId) -> String {
        let own = self.source_name(id);
        let painted = match self.containment.parent(id) {
            Some(frame) if self.is_declaration(id) && self.is_declaration(frame) => {
                contextual(&own, &self.source_name(frame)).to_owned()
            }
            _ => own,
        };
        self.renamed(id, painted)
    }

    fn is_declaration(&self, id: &ElementId) -> bool {
        self.graph.element(id).is_some_and(|element| {
            matches!(
                element.kind(),
                ElementKind::Module | ElementKind::Type | ElementKind::Function
            )
        })
    }

    /// A name with what the plan makes of it written after it. The new name
    /// is written as the old one is: a renamed directory stays a directory.
    fn renamed(&self, id: &ElementId, name: String) -> String {
        match self.renames.new_name(id) {
            Some(new) => {
                let new = match self.graph.element(id) {
                    Some(element) => written(element.kind(), new),
                    None => new.to_owned(),
                };
                format!("{name} {} {new}", glyph::BECOMES)
            }
            None => name,
        }
    }

    /// The name the graph gives an element, whatever the plan says of it,
    /// and the id where the graph holds no such element: a row must read
    /// even where it names nothing the graph holds.
    pub(crate) fn source_name(&self, id: &ElementId) -> String {
        self.graph
            .element(id)
            .map_or_else(|| id.to_string(), written_name)
    }
}

/// The name an element is written under wherever the interface names it.
pub(crate) fn written_name(element: &Element) -> String {
    written(element.kind(), element.name().as_str())
}

/// A name as an element of one kind writes it: a directory's name ends in a
/// slash, so it reads as a directory and apart from a file of the same name.
fn written(kind: ElementKind, name: &str) -> String {
    match kind {
        ElementKind::Directory => format!("{name}/"),
        ElementKind::File | ElementKind::Module | ElementKind::Type | ElementKind::Function => {
            name.to_owned()
        }
    }
}

/// One element on a path through the picture: the name it is written under,
/// and how the name inside it joins on.
pub(crate) struct Step {
    name: String,
    joint: Joint,
}

/// What stands between a name on a path and the name inside it.
#[derive(Clone, Copy)]
enum Joint {
    /// Nothing: a directory's name already ends in the slash that joins
    /// what it holds, `crates/app/lib.rs`.
    Slash,
    /// The container step: a file or a declaration has no slash of its own
    /// to hold a name by, `lib.rs › Config`.
    Container,
}

impl Joint {
    fn of(kind: ElementKind) -> Self {
        match kind {
            ElementKind::Directory => Joint::Slash,
            ElementKind::File | ElementKind::Module | ElementKind::Type | ElementKind::Function => {
                Joint::Container
            }
        }
    }
}

impl Step {
    /// An element as the sources name it.
    pub(crate) fn of(element: &Element) -> Self {
        Self {
            name: written_name(element),
            joint: Joint::of(element.kind()),
        }
    }
}

/// Steps written as one path, outermost first.
pub(crate) fn path<'s>(steps: impl IntoIterator<Item = &'s Step>) -> String {
    let mut text = String::new();
    let mut joint = None;
    for step in steps {
        if let Some(Joint::Container) = joint {
            text.push_str(glyph::CONTAINER_STEP);
        }
        text.push_str(&step.name);
        joint = Some(step.joint);
    }
    text
}

/// The names of one list, each standing apart from the rest of that list.
///
/// A panel lists rows about elements from all over the picture, where two
/// short names collide freely: three directories each hold a `lib.rs`, and
/// three rows reading `lib.rs` name nothing. A name another row of the same
/// list shares therefore gains the boxes above it, one step outward at a
/// time, until the rows read apart. A name no other row shares stays as
/// short as it was.
pub(crate) struct Distinct {
    names: BTreeMap<ElementId, String>,
}

impl Distinct {
    /// The name one row of the list carries. An id the list was not built
    /// from answers with its own text, so a row always reads.
    pub(crate) fn name<'a>(&'a self, id: &'a ElementId) -> &'a str {
        self.names
            .get(id)
            .map_or_else(|| id.as_str(), String::as_str)
    }
}

/// One subject of a list: the name it carries while nothing collides with
/// it, and the boxes above it, nearest first, to fall back on.
struct Entry {
    id: ElementId,
    name: Step,
    above: Vec<Step>,
}

impl Entry {
    /// The name behind its nearest `steps` boxes, outermost first, as a path
    /// through the picture reads.
    fn text(&self, steps: usize) -> String {
        path(self.above[..steps].iter().rev().chain([&self.name]))
    }
}

/// Lengthens every name another entry shares by one box at a time, and
/// stops when the names stand apart or no entry has a box left to add.
fn distinguish(entries: &[Entry]) -> BTreeMap<ElementId, String> {
    let mut steps = vec![0usize; entries.len()];
    loop {
        let mut shared: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, entry) in entries.iter().enumerate() {
            shared
                .entry(entry.text(steps[index]))
                .or_default()
                .push(index);
        }
        let mut grew = false;
        for group in shared.values().filter(|group| group.len() > 1) {
            for index in group {
                if steps[*index] < entries[*index].above.len() {
                    steps[*index] += 1;
                    grew = true;
                }
            }
        }
        if !grew {
            return shared
                .into_iter()
                .flat_map(|(text, group)| {
                    group
                        .into_iter()
                        .map(move |index| (entries[index].id.clone(), text.clone()))
                })
                .collect();
        }
    }
}

/// The part of a name its frame does not already spell. A declaration's
/// name carries the declarations around it, and the frame beside it spells
/// them again: the box shows the segment below the frame instead. The
/// stripping applies at every level, because each frame drops its own
/// frame's part in turn. A name that merely starts like its frame keeps all
/// of its text.
fn contextual<'a>(name: &'a str, frame: &str) -> &'a str {
    let Some(rest) = name.strip_prefix(frame) else {
        return name;
    };
    // Only punctuation joins a qualified name to the segment below it,
    // whatever the source language writes: nothing else may fall away here.
    let segment = rest.trim_start_matches(|character: char| !name_character(character));
    if segment.is_empty() || segment.len() == rest.len() {
        return name;
    }
    segment
}

fn name_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

pub(crate) fn kind_symbol(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Directory => glyph::DIRECTORY,
        ElementKind::File => glyph::FILE,
        ElementKind::Module => glyph::MODULE,
        ElementKind::Type => glyph::TYPE,
        ElementKind::Function => glyph::FUNCTION,
    }
}

/// What the glyph stands for, in words. A picture has room for a mark
/// alone; a panel beside it has room to say the kind outright.
pub(crate) fn kind_name(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Directory => "Directory",
        ElementKind::File => "File",
        ElementKind::Module => "Inline module",
        ElementKind::Type => "Type",
        ElementKind::Function => "Function",
    }
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{AnalyzerName, Colour, MarkLabel, PackageName};
    use cutaway_lenses::{Cut, boundary_view};

    use super::*;
    use crate::fixture::{ROOT_NAME, analyzer, graph_of, id, name};

    /// A file holding the type `Analyzer`, which holds its method
    /// `Analyzer::analyze`, inside the directory `core`.
    fn view() -> ArchitectureGraph {
        graph_of(
            &[
                "core",
                "core/ports.rs",
                "core/ports.rs#type:Analyzer",
                "core/ports.rs#function:Analyzer::analyze",
            ],
            &[
                ("core", "core/ports.rs"),
                ("core/ports.rs", "core/ports.rs#type:Analyzer"),
                (
                    "core/ports.rs#type:Analyzer",
                    "core/ports.rs#function:Analyzer::analyze",
                ),
            ],
            &[],
        )
    }

    #[test]
    fn a_declaration_drops_the_part_of_its_name_the_frame_around_it_spells() {
        let view = view();
        assert_eq!(
            Labels::of(&view)
                .label(&id("core/ports.rs#function:Analyzer::analyze"))
                .name,
            "analyze"
        );
    }

    #[test]
    fn a_declaration_standing_in_its_file_keeps_its_whole_name() {
        let view = graph_of(
            &["core/ports.rs", "core/ports.rs#function:Analyzer::analyze"],
            &[("core/ports.rs", "core/ports.rs#function:Analyzer::analyze")],
            &[],
        );
        assert_eq!(
            Labels::of(&view)
                .label(&id("core/ports.rs#function:Analyzer::analyze"))
                .name,
            "Analyzer::analyze",
            "with types switched off the method names the type it belongs to"
        );
    }

    #[test]
    fn a_name_that_merely_starts_like_its_frame_stays_whole() {
        let view = graph_of(
            &["plan.rs", "plan.rs#type:Plan", "plan.rs#function:Planner"],
            &[
                ("plan.rs", "plan.rs#type:Plan"),
                ("plan.rs#type:Plan", "plan.rs#function:Planner"),
            ],
            &[],
        );
        assert_eq!(
            Labels::of(&view)
                .label(&id("plan.rs#function:Planner"))
                .name,
            "Planner"
        );
    }

    #[test]
    fn a_file_named_like_its_directory_keeps_its_whole_name() {
        let view = graph_of(
            &["config", "config/config.go"],
            &[("config", "config/config.go")],
            &[],
        );
        assert_eq!(
            Labels::of(&view).label(&id("config/config.go")).name,
            "config.go",
            "the tree names a file, and its directory spells no part of that name"
        );
    }

    #[test]
    fn a_folded_box_reads_the_names_of_its_whole_chain() {
        let graph = graph_of(
            &[
                ".",
                "crates",
                "crates/app",
                "crates/app/main.rs",
                "README.md",
            ],
            &[
                (".", "crates"),
                (".", "README.md"),
                ("crates", "crates/app"),
                ("crates/app", "crates/app/main.rs"),
            ],
            &[],
        );
        let view = boundary_view(&graph, &Cut::whole()).unwrap();
        assert_eq!(
            Labels::of(&view.graph).label(&id("crates/app")).name,
            "crates/app/"
        );
    }

    #[test]
    fn a_directory_reads_with_a_trailing_slash_and_a_file_without() {
        let view = graph_of(
            &[".", "config", "config/config.go"],
            &[(".", "config"), ("config", "config/config.go")],
            &[],
        );
        let labels = Labels::of(&view);
        assert_eq!(
            labels.label(&ElementId::root()).name,
            format!("{ROOT_NAME}/")
        );
        assert_eq!(labels.label(&id("config")).name, "config/");
        assert_eq!(labels.qualified(&id("config")), "config/");
        assert_eq!(labels.label(&id("config/config.go")).name, "config.go");
    }

    #[test]
    fn a_renamed_directory_reads_as_a_directory_on_both_sides() {
        let view = view();
        let renames = renaming("core", "engine");
        assert_eq!(
            Labels::renaming(&view, &renames).label(&id("core")).name,
            format!("core/ {} engine/", glyph::BECOMES)
        );
    }

    #[test]
    fn a_leaf_shows_its_kind_and_a_frame_does_not() {
        let view = view();
        let labels = Labels::of(&view);
        assert_eq!(
            labels
                .label(&id("core/ports.rs#function:Analyzer::analyze"))
                .aside,
            Aside::Glyph(kind_symbol(ElementKind::Function))
        );
        assert_eq!(labels.label(&id("core/ports.rs")).aside, Aside::Nothing);
        assert_eq!(labels.label(&id("core")).aside, Aside::Nothing);
    }

    fn renaming(subject: &str, to: &str) -> Renames {
        let mut plan = cutaway_planning::Plan::new();
        plan.plan_modification(cutaway_planning::Modification {
            subject: id(subject),
            kind: ModificationKind::Rename { to: name(to) },
            note: None,
        });
        Renames::of(&plan)
    }

    #[test]
    fn a_renamed_box_reads_as_the_name_it_becomes() {
        let view = view();
        let renames = renaming("core/ports.rs#function:Analyzer::analyze", "parse");
        let labels = Labels::renaming(&view, &renames);
        let method = id("core/ports.rs#function:Analyzer::analyze");
        assert_eq!(
            labels.label(&method).name,
            format!("analyze {} parse", glyph::BECOMES),
            "the box still drops the part its frame spells"
        );
        assert_eq!(
            labels.qualified(&method),
            format!("Analyzer::analyze {} parse", glyph::BECOMES)
        );
    }

    #[test]
    fn a_renamed_frame_leaves_the_names_inside_it_as_short_as_they_were() {
        let view = view();
        let renames = renaming("core/ports.rs#type:Analyzer", "Reader");
        let labels = Labels::renaming(&view, &renames);
        assert_eq!(
            labels
                .label(&id("core/ports.rs#function:Analyzer::analyze"))
                .name,
            "analyze",
            "the part a box drops is the one the sources spell"
        );
        assert_eq!(
            labels.qualified(&id("core/ports.rs#type:Analyzer")),
            format!("Analyzer {} Reader", glyph::BECOMES),
            "a text beside the picture names the frame rename included"
        );
    }

    #[test]
    fn a_name_beside_the_picture_keeps_the_part_a_box_drops() {
        let view = view();
        assert_eq!(
            Labels::of(&view).qualified(&id("core/ports.rs#function:Analyzer::analyze")),
            "Analyzer::analyze"
        );
    }

    /// The root holding two directories that each hold a `lib.rs`, and one
    /// file no other directory repeats.
    fn libraries() -> ArchitectureGraph {
        graph_of(
            &[
                ".",
                "gui",
                "gui/lib.rs",
                "gui/label.rs",
                "lenses",
                "lenses/lib.rs",
            ],
            &[
                (".", "gui"),
                (".", "lenses"),
                ("gui", "gui/lib.rs"),
                ("gui", "gui/label.rs"),
                ("lenses", "lenses/lib.rs"),
            ],
            &[],
        )
    }

    #[test]
    fn a_name_repeated_in_a_list_gains_its_container_and_never_the_root() {
        let view = libraries();
        let labels = Labels::of(&view);
        let listed = [id("gui/lib.rs"), id("lenses/lib.rs")];
        let names = labels.distinct(&listed);
        assert_eq!(names.name(&listed[0]), "gui/lib.rs");
        assert_eq!(names.name(&listed[1]), "lenses/lib.rs");
    }

    #[test]
    fn a_name_inside_a_file_stands_apart_from_it_by_the_container_step() {
        let view = graph_of(
            &[
                "core",
                "core/ports.rs",
                "core/ports.rs#type:Analyzer",
                "core/model.rs",
                "core/model.rs#type:Analyzer",
            ],
            &[
                ("core", "core/ports.rs"),
                ("core", "core/model.rs"),
                ("core/ports.rs", "core/ports.rs#type:Analyzer"),
                ("core/model.rs", "core/model.rs#type:Analyzer"),
            ],
            &[],
        );
        let listed = [
            id("core/ports.rs#type:Analyzer"),
            id("core/model.rs#type:Analyzer"),
        ];
        let labels = Labels::of(&view);
        let names = labels.distinct(&listed);
        assert_eq!(
            names.name(&listed[0]),
            ["ports.rs", "Analyzer"].join(glyph::CONTAINER_STEP)
        );
    }

    #[test]
    fn a_name_inside_a_renamed_directory_stands_apart_from_the_rename() {
        let view = libraries();
        let renames = renaming("gui", "shell");
        let labels = Labels::renaming(&view, &renames);
        let listed = [id("gui/lib.rs"), id("lenses/lib.rs")];
        assert_eq!(
            labels.distinct(&listed).name(&listed[0]),
            [
                format!("gui/ {} shell/", glyph::BECOMES),
                "lib.rs".to_owned()
            ]
            .join(glyph::CONTAINER_STEP),
            "lib.rs joined onto the new name would read as shell/lib.rs"
        );
    }

    #[test]
    fn a_unique_name_stays_short() {
        let view = libraries();
        let labels = Labels::of(&view);
        let listed = [id("gui/lib.rs"), id("lenses/lib.rs"), id("gui/label.rs")];
        let names = labels.distinct(&listed);
        assert_eq!(names.name(&listed[2]), "label.rs");
    }

    #[test]
    fn a_measured_label_carries_the_glyph_the_canvas_paints() {
        let view = view();
        let labels = Labels::of(&view);
        let leaf = labels.label(&id("core/ports.rs#function:Analyzer::analyze"));
        assert_eq!(leaf.text(), format!("{} analyze", glyph::FUNCTION));
    }

    #[test]
    fn a_count_reads_in_words() {
        assert_eq!(FileCount(0).words(), "0 files");
        assert_eq!(FileCount(1).words(), "1 file");
        assert_eq!(FileCount(2).words(), "2 files");
    }

    #[test]
    fn labels_built_without_counts_write_none() {
        let view = graph_of(&["core"], &[], &[]);
        assert_eq!(Labels::of(&view).label(&id("core")).aside, Aside::Nothing);
        assert_eq!(Labels::of(&view).closed(&id("core")).aside, Aside::Nothing);
    }

    #[test]
    fn a_closed_directory_writes_its_count_and_no_glyph_and_its_text_leaves_the_count_out() {
        let view = graph_of(&["core"], &[], &[]);
        let counts = FileCounts::of(&graph_of(
            &["core", "core/ports.rs"],
            &[("core", "core/ports.rs")],
            &[],
        ));
        let label = Labels::of(&view).counting(&counts).label(&id("core"));
        assert_eq!(label.aside, Aside::Count(FileCount(1)));
        assert_eq!(label.text(), "core/");
    }

    #[test]
    fn a_box_reads_its_closed_label_whether_or_not_it_is_open_and_a_frame_writes_no_count() {
        let view = view();
        let counts = FileCounts::of(&view);
        let labels = Labels::of(&view).counting(&counts);

        assert_eq!(labels.label(&id("core")).aside, Aside::Nothing);
        assert_eq!(labels.closed(&id("core")).aside, Aside::Count(FileCount(1)));
        assert_eq!(
            labels.closed(&id("core/ports.rs")).aside,
            Aside::Glyph(glyph::FILE),
            "a closed file writes its glyph and no count"
        );
    }

    fn mark(by: &str, label: &str, package: &str, red: u8) -> Mark {
        Mark {
            analyzer: AnalyzerName::new(by).unwrap(),
            label: MarkLabel::new(label).unwrap(),
            package: PackageName::new(package).unwrap(),
            colour: Colour {
                red,
                green: 20,
                blue: 30,
            },
        }
    }

    #[test]
    fn a_box_writes_its_marks_as_their_labels_in_the_order_they_are_held() {
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                id("engine"),
                name("engine"),
                BTreeSet::from([
                    mark("Beta", "beta module", "acme/engine", 200),
                    mark("Alpha", "alpha package", "acme-engine", 100),
                ]),
            ))
            .unwrap();
        assert_eq!(
            Labels::of(&graph).label(&id("engine")).marks,
            [
                MarkTag {
                    text: "alpha package".to_owned(),
                    ink: Color32::from_rgb(100, 20, 30),
                },
                MarkTag {
                    text: "beta module".to_owned(),
                    ink: Color32::from_rgb(200, 20, 30),
                },
            ],
            "the row names the kind of each mark and leaves the package to the panel"
        );
    }

    #[test]
    fn a_box_without_marks_writes_none() {
        let view = view();
        assert!(Labels::of(&view).label(&id("core")).marks.is_empty());
    }

    #[test]
    fn a_mark_reads_as_its_label_and_its_package_in_its_own_colour() {
        let mark = Mark {
            analyzer: analyzer(),
            label: MarkLabel::new("alpha package").unwrap(),
            package: PackageName::new("acme-engine").unwrap(),
            colour: Colour {
                red: 10,
                green: 20,
                blue: 30,
            },
        };
        assert_eq!(mark_text(&mark), "alpha package acme-engine");
        assert_eq!(mark_ink(&mark), Color32::from_rgb(10, 20, 30));
    }
}
