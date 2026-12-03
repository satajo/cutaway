//! The port through which scenarios drive the application.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_analyzer_bazel::BazelSourceAnalyzer;
use cutaway_analyzer_go::GoSourceAnalyzer;
use cutaway_analyzer_python::PythonSourceAnalyzer;
use cutaway_analyzer_rust::RustSourceAnalyzer;
use cutaway_analyzer_typescript::TypeScriptSourceAnalyzer;
use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, DependencyKind, Element, ElementId, ElementKind, ElementName,
    Relation, RelationKind,
};
use cutaway_comparison::{Comparison, ElementChange, Presence};
use cutaway_inspection::ports::source_analyzer::SourceAnalyzer;
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourcePath};
use cutaway_inspection::{DeclaredGap, Inspection, inspect};
use cutaway_lenses::{
    BoundaryView, Cut, ResultKind, Setting, Switch, Switchboard, boundary_view, find,
};
use cutaway_planning::ports::plan_store::PlanStore;
use cutaway_planning::{
    GroupStanding, Modification, ModificationKind, Note, Plan, PlannedKind, ProposedChange,
    SplitParts, Subject, addition_of_element,
};

use crate::fakes::{InMemoryPlanStore, InMemorySourceTree};

/// What every scenario may do to the application, stated in domain terms.
/// Implementations decide which surface receives the actions.
///
/// A scenario names a box the way the tree names it, never by the name the
/// box draws with:
///
/// - The root is `.`.
/// - A directory or a file is its path from the root: `crates/engine/src`,
///   `crates/engine/Cargo.toml`. Any directory of a folded chain names the
///   chain's box.
/// - A declaration is `<its name> in <the path of its file>`: `Engine in
///   src/lib.rs`, `Engine::new in src/lib.rs`. Two declarations of one file
///   answering to one such name name neither of them.
///
/// Every answer naming a box names it the same way. An action naming a box
/// the picture does not draw fails; a question about one stops the scenario,
/// because an answer about a box that is not there would read as agreement.
pub trait ApplicationDriver {
    /// Lays a file down in the project's sources. Its contents are bytes, as
    /// on disk, so a file need not be text.
    fn add_source_file(&mut self, path: &str, contents: &[u8]);
    /// Lays a file down in one named version of the project's sources. The
    /// versions of a scenario are independent source trees; a version never
    /// named holds nothing.
    fn add_source_file_in_version(&mut self, version: &str, path: &str, contents: &[u8]);
    fn inspect_project(&mut self) -> Result<(), String>;
    /// Reads the architecture anew: the root box open over the first layer
    /// of the tree, every switch on. A scope stands through it.
    fn view_boundaries(&mut self) -> Result<(), String>;
    /// Inspects both named versions and views their comparison: the union
    /// architecture through a fresh cut, the root box open over the first
    /// layer, every switch on.
    fn compare_versions(&mut self, before: &str, after: &str) -> Result<(), String>;
    /// Everywhere an analyzer could not read what the inspected project's
    /// sources hold: one line per place, `<path>: <what stood in the way>`.
    /// A gap of an analyzer the picture has switched wholly off is not
    /// declared: with nothing of its reading in the picture, nothing of it
    /// is missing.
    fn analysis_gaps(&self) -> Vec<String>;
    /// The same declaration about one version of a comparison, worded and
    /// switched the same way.
    fn analysis_gaps_in_version(&self, version: &str) -> Vec<String>;
    /// How one drawn box reads in the comparison picture: "added",
    /// "removed", or "modified". None while the comparison leaves it alone.
    fn change_reading_of(&self, name: &str) -> Option<String>;
    /// How the drawn connection between two boxes reads: "added" when every
    /// dependency behind it arrives, "removed" when every one goes,
    /// "changed" when the mix shifts while the connection stays, and
    /// "unchanged" while the comparison leaves it alone. None while the
    /// picture draws no such connection.
    fn connection_reading_of(&self, from: &str, to: &str) -> Option<String>;
    /// Opens every box at once, so the whole tree stands in the picture.
    fn open_all_boundaries(&mut self) -> Result<(), String>;
    /// Sets one kind of result of one analyzer, the analyzer named as it
    /// names itself ("Rust", "Go", "TypeScript", "Python", "Bazel"). Fails
    /// for a switch the analyzer does not offer, because it found nothing of
    /// that kind.
    fn switch_result(
        &mut self,
        analyzer: &str,
        kind: ResultKind,
        setting: Setting,
    ) -> Result<(), String>;
    /// Sets every switch one analyzer offers in one act. Fails for an
    /// analyzer offering none.
    fn switch_analyzer(&mut self, analyzer: &str, setting: Setting) -> Result<(), String>;
    /// Sets one kind of result across every analyzer offering it, in one
    /// act. Fails where no analyzer offers it.
    fn switch_kind(&mut self, kind: ResultKind, setting: Setting) -> Result<(), String>;
    /// Opens one box a step deeper than the rest of the picture.
    fn expand_boundary(&mut self, name: &str) -> Result<(), String>;
    /// Opens one box and everything beneath it in a single act.
    fn expand_boundary_fully(&mut self, name: &str) -> Result<(), String>;
    /// Closes one box a step back.
    fn collapse_boundary(&mut self, name: &str) -> Result<(), String>;
    /// Scopes the picture to one box: it and the partners at its border,
    /// and nothing else.
    fn focus_boundary(&mut self, name: &str) -> Result<(), String>;
    /// Puts the whole project back in the picture.
    fn unfocus(&mut self);
    /// Every box the picture draws.
    fn boundary_names(&self) -> Vec<String>;
    /// The name one box draws with: its name on disk, the names of a folded
    /// chain joined by `/`, the repository's name for the root, and a
    /// declaration's own name.
    fn drawn_name_of(&self, name: &str) -> String;
    /// The marks one box shows, each as `<label> <package>`: `rust crate
    /// acme-engine`.
    fn marks_of(&self, name: &str) -> Vec<String>;
    fn connections(&self) -> Vec<(String, String)>;
    /// The kinds of dependency the drawn connection between two boxes
    /// carries, `import` and `declared`: the switched-on origins of the
    /// dependencies behind it. None while the picture draws no such
    /// connection.
    fn dependency_kinds_of(&self, from: &str, to: &str) -> Option<BTreeSet<String>>;
    /// What a search for `query` finds, the most direct answer first, each
    /// named as a box is named.
    fn search(&self, query: &str) -> Vec<String>;
    /// Takes one hit of a search: the picture opens and switches on what it
    /// takes to show it, and the answer is the box the hit shows as.
    fn reveal_hit(&mut self, query: &str, hit: &str) -> Result<String, String>;
    fn sever_connection(&mut self, from: &str, to: &str) -> Result<(), String>;
    fn draw_connection(&mut self, from: &str, to: &str) -> Result<(), String>;
    fn annotate_connection(&mut self, from: &str, to: &str, note: &str) -> Result<(), String>;
    /// Marks one box, everything inside it, and the couplings crossing its
    /// border for removal. A box that exists only in the plan is erased
    /// instead: its addition, everything planned inside it, every planned
    /// connection touching them and their notes leave the plan.
    fn plan_element_removal(&mut self, name: &str) -> Result<(), String>;
    /// Withdraws a planned removal, the severings planned with it included.
    fn restore_element(&mut self, name: &str) -> Result<(), String>;
    /// Plans a new element inside a box: a directory or a file inside a
    /// directory, a type or a function inside a file.
    fn add_element_inside(
        &mut self,
        parent: &str,
        kind: PlannedKind,
        name: &str,
    ) -> Result<(), String>;
    /// States that one element keeps everything but its name.
    fn plan_rename(&mut self, name: &str, to: &str) -> Result<(), String>;
    /// States that one element becomes the several named here.
    fn plan_split(&mut self, name: &str, parts: &[&str]) -> Result<(), String>;
    /// States that one element folds into another that already exists.
    fn plan_merge(&mut self, name: &str, into: &str) -> Result<(), String>;
    /// States that the insides of one element change while its place does
    /// not. The note beside it carries the description.
    fn plan_rework(&mut self, name: &str) -> Result<(), String>;
    /// Leaves the element exactly as the sources have it.
    fn discard_modification(&mut self, name: &str) -> Result<(), String>;
    /// What the plan states about one element that stays, in words: "rename
    /// to engine", "split into engine, transport", "merge into
    /// crates/engine", or "rework". None while the plan states nothing
    /// about it.
    fn modification_of(&self, name: &str) -> Option<String>;
    /// Writes a remark about one element: the rationale of the modification
    /// it carries, or - with none - a note on the element as it stands.
    fn annotate_element(&mut self, name: &str, note: &str) -> Result<(), String>;
    fn note_on_element(&self, name: &str) -> Option<String>;
    /// What one box directly holds.
    fn contents_of(&self, name: &str) -> Vec<String>;
    fn element_removal_is_planned(&self, name: &str) -> bool;
    fn element_addition_is_planned(&self, name: &str) -> bool;
    fn removal_is_planned(&self, from: &str, to: &str) -> bool;
    fn addition_is_planned(&self, from: &str, to: &str) -> bool;
    fn note_on_connection(&self, from: &str, to: &str) -> Option<String>;
    fn saved_plan(&self) -> Option<Plan>;
    fn working_plan(&self) -> Plan;
}

/// A box as a scenario names it. See [`ApplicationDriver`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum BoxName {
    /// A directory or a file, by the id its path mints; the root as `.`.
    Path(ElementId),
    /// A declaration, by its own name and the id of its file.
    Declaration { name: ElementName, file: ElementId },
}

/// What separates a declaration's name from its file's path. Declaration
/// names hold no spaces, and the paths of the fixtures hold none either.
const DECLARED_IN: &str = " in ";

impl BoxName {
    fn parse(spoken: &str) -> Result<Self, String> {
        match spoken.split_once(DECLARED_IN) {
            Some((name, file)) => Ok(Self::Declaration {
                name: ElementName::new(name).map_err(|error| error.to_string())?,
                file: path_id(file)?,
            }),
            None => Ok(Self::Path(path_id(spoken)?)),
        }
    }
}

/// The id of the directory or file at a path from the root, the root being
/// `.`.
fn path_id(path: &str) -> Result<ElementId, String> {
    if path == "." {
        return Ok(ElementId::root());
    }
    if path.is_empty() {
        return Err("an empty path names nothing; the root is .".to_owned());
    }
    DirectoryPath::new(path)
        .map(|path| path.element_id())
        .map_err(|error| error.to_string())
}

fn is_declaration(element: &Element) -> bool {
    !matches!(element.kind(), ElementKind::Directory | ElementKind::File)
}

/// The file a declaration is written in: the nearest file holding it.
fn file_of<'g>(graph: &'g ArchitectureGraph, id: &ElementId) -> Option<&'g ElementId> {
    let mut current = id;
    loop {
        let holder = graph
            .relations()
            .find(|relation| relation.kind == RelationKind::Contains && relation.to == *current)
            .map(|relation| &relation.from)?;
        if graph
            .element(holder)
            .is_some_and(|element| element.kind() == ElementKind::File)
        {
            return Some(holder);
        }
        current = holder;
    }
}

/// The kind of dependency as a scenario speaks it.
fn spoken_dependency_kind(kind: DependencyKind) -> &'static str {
    match kind {
        DependencyKind::Import => "import",
        DependencyKind::Declared => "declared",
    }
}

/// Every analyzer the application reads with, in the order the composition
/// root asks them. Every inspection a scenario triggers reads through this
/// set.
const ANALYZERS: [&dyn SourceAnalyzer; 5] = [
    &RustSourceAnalyzer,
    &GoSourceAnalyzer,
    &TypeScriptSourceAnalyzer,
    &PythonSourceAnalyzer,
    &BazelSourceAnalyzer,
];

/// Drives the application cores in-process, with the same analyzers the
/// composition root wires into the real application.
#[derive(Debug, Default)]
pub struct InProcessDriver {
    sources: InMemorySourceTree,
    /// The sources of each named version, one independent tree per version.
    /// A comparison inspects two of them; the unversioned `sources` stay out
    /// of it, so a scenario may explore one project and compare another.
    versioned_sources: BTreeMap<String, InMemorySourceTree>,
    /// The comparison the picture reads, while the picture reads one.
    comparing: Option<Comparing>,
    graph: Option<ArchitectureGraph>,
    /// Everywhere the analyzers fell short of the inspected sources. It
    /// belongs beside the graph it qualifies, so every reading of the project
    /// replaces it whole.
    gaps: Vec<DeclaredGap>,
    /// The architecture the picture is cut from: the inspected graph with
    /// the plan's own additions drawn in, or the union of a comparison. The
    /// lens reads this, and so do search and every question about where an
    /// element sits.
    viewed: Option<ArchitectureGraph>,
    cut: Option<Cut>,
    view: Option<BoundaryView>,
    plan: Plan,
    store: InMemoryPlanStore,
}

/// One comparison the picture reads: the union architecture the boxes are
/// cut from and how every box and connection changed, together with what
/// the reading of each compared version fell short of.
///
/// The gaps travel inside the comparison rather than beside it, because they
/// qualify these two readings and no others: a comparison the picture leaves
/// behind takes its declarations with it.
#[derive(Debug)]
struct Comparing {
    comparison: Comparison,
    gaps: BTreeMap<String, Vec<DeclaredGap>>,
}

impl InProcessDriver {
    fn view(&self) -> &BoundaryView {
        self.view.as_ref().expect("a boundary view is active")
    }

    fn viewed(&self) -> &ArchitectureGraph {
        self.viewed.as_ref().expect("a project is inspected")
    }

    /// What one named version reads as: its architecture, and everywhere the
    /// analyzers could not read what stands in it. A version no step ever
    /// named holds no files, and an empty tree inspects to a lone root rather
    /// than to a failure.
    fn reading_of_version(&self, version: &str) -> Result<Inspection, String> {
        let nothing = InMemorySourceTree::default();
        let sources = self.versioned_sources.get(version).unwrap_or(&nothing);
        inspect(sources, &ANALYZERS).map_err(|error| error.to_string())
    }

    /// The boxes the picture draws, by id. A comparison reads a change at
    /// these and nowhere else: what changed out of sight speaks from the
    /// nearest one of them.
    fn rendered(&self) -> BTreeSet<ElementId> {
        self.view()
            .graph
            .elements()
            .map(|element| element.id.clone())
            .collect()
    }

    /// Paints the current cut anew, exactly as the GUI does after the reader
    /// opens or closes a box: the lens views the architecture with the plan's
    /// own additions drawn in, so a planned element and a drawn connection
    /// roll up at every cut the way the concrete ones do.
    ///
    /// A comparison is the exception: it reads what history did, while the
    /// plan speaks about what is to come, so the plan stays out of the
    /// comparison picture entirely.
    fn rebuild_view(&mut self) -> Result<(), String> {
        let cut = self.cut.as_ref().ok_or("no boundary view yet")?;
        // The comparison carries its own architecture - the union of the two
        // versions - so the inspected project stands untouched behind it, and
        // viewing the boundaries again returns to it unchanged.
        let viewed = if let Some(comparing) = &self.comparing {
            comparing.comparison.union().clone()
        } else {
            let graph = self.graph.as_ref().ok_or("no project inspected yet")?;
            self.plan.viewed_architecture(graph)
        };
        let view = boundary_view(&viewed, cut).map_err(|error| error.to_string())?;
        self.viewed = Some(viewed);
        self.view = Some(view);
        Ok(())
    }

    fn step_boundary(
        &mut self,
        name: &str,
        step: fn(&mut Cut, &BoundaryView, &ElementId) -> bool,
    ) -> Result<(), String> {
        let id = self.boundary_id(name)?;
        let view = self.view.as_ref().ok_or("no boundary view yet")?;
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        if !step(cut, view, &id) {
            return Err(format!("the boundary {name} opens or closes no further"));
        }
        self.rebuild_view()
    }

    /// The box a scenario's name names in the picture.
    ///
    /// A name two declarations answer to names neither of them, so the
    /// scenario stops on it: picking the first would let the scenario pass
    /// while speaking about something else than it says.
    fn boundary_id(&self, name: &str) -> Result<ElementId, String> {
        let view = self.view.as_ref().ok_or("no boundary view yet")?;
        match BoxName::parse(name)? {
            BoxName::Path(id) => {
                let standing = view.folded.get(&id).cloned().unwrap_or(id);
                if view.graph.element(&standing).is_some() {
                    Ok(standing)
                } else {
                    Err(format!("the picture draws no boundary {name}"))
                }
            }
            BoxName::Declaration {
                name: declared,
                file,
            } => {
                let answering: Vec<&ElementId> = view
                    .graph
                    .elements()
                    .filter(|element| is_declaration(element) && *element.name() == declared)
                    .map(|element| &element.id)
                    .filter(|id| file_of(self.viewed(), id) == Some(&file))
                    .collect();
                match answering.as_slice() {
                    [] => Err(format!("the picture draws no boundary {name}")),
                    [only] => Ok((*only).clone()),
                    several => panic!(
                        "the name {name} answers for several boundaries: {:?}",
                        several.iter().map(|id| id.as_str()).collect::<Vec<&str>>()
                    ),
                }
            }
        }
    }

    /// One box a question is asked about. A question answers about the box a
    /// scenario names or about nothing at all, so a name the picture draws no
    /// box for stops the scenario.
    fn boundary(&self, name: &str) -> ElementId {
        self.boundary_id(name)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// One box of the picture as it draws.
    fn drawn(&self, name: &str) -> &Element {
        let id = self.boundary(name);
        self.view()
            .graph
            .element(&id)
            .expect("a named boundary is drawn")
    }

    /// The name a scenario knows one element of the viewed architecture by.
    fn scenario_name(&self, id: &ElementId) -> String {
        let viewed = self.viewed();
        match viewed.element(id) {
            Some(element) if is_declaration(element) => {
                let file = file_of(viewed, id).expect("every declaration lies in a file");
                format!("{}{DECLARED_IN}{file}", element.name())
            }
            _ => id.to_string(),
        }
    }

    /// The switches the architecture the picture is cut from offers.
    fn switchboard(&self) -> Result<Switchboard, String> {
        let viewed = self.viewed.as_ref().ok_or("no project inspected yet")?;
        Ok(Switchboard::of(viewed))
    }

    /// Sets switches on the cut and paints the picture anew.
    fn switch(&mut self, set: impl FnOnce(&mut Cut, &Switchboard)) -> Result<(), String> {
        let board = self.switchboard()?;
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        set(cut, &board);
        self.rebuild_view()
    }

    /// The gaps a reader beside the picture is told of: those of every
    /// analyzer the current cut leaves at least partly on, and every gap
    /// while no picture is cut. Each speaks the words the gap itself speaks.
    fn declared(&self, gaps: &[DeclaredGap]) -> Vec<String> {
        let off = |gap: &DeclaredGap| match (&self.cut, &self.viewed) {
            (Some(cut), Some(viewed)) => {
                cut.analyzer_is_off(&Switchboard::of(viewed), &gap.analyzer)
            }
            _ => false,
        };
        gaps.iter()
            .filter(|gap| !off(gap))
            .map(DeclaredGap::to_string)
            .collect()
    }

    /// Puts one planned element in the plan and in the picture, exactly as
    /// the shell does: the element and its containment, then the view anew,
    /// then the plan on disk.
    fn plan_addition(
        &mut self,
        parent: &ElementId,
        kind: PlannedKind,
        name: &str,
    ) -> Result<(), String> {
        let name = ElementName::new(name).map_err(|error| error.to_string())?;
        let viewed = self.viewed.as_ref().ok_or("no project inspected yet")?;
        let changes =
            addition_of_element(viewed, parent, kind, &name).map_err(|error| error.to_string())?;
        for change in changes {
            self.plan
                .propose(change)
                .map_err(|error| error.to_string())?;
        }
        self.rebuild_view()?;
        self.save()
    }

    fn connection(&self, from: &str, to: &str) -> Relation {
        Relation {
            from: self.boundary(from),
            to: self.boundary(to),
            kind: RelationKind::DependsOn,
        }
    }

    /// Every concrete dependency behind the connection between two named
    /// boxes. The plan anchors to these, never to the box pair, so a markup
    /// holds at whatever cut the dependencies reattach. An empty answer says
    /// the picture draws no such connection, and nothing else: a name no box
    /// answers to stopped the scenario already.
    fn concrete_behind(&self, from: &str, to: &str) -> BTreeSet<Relation> {
        self.view().concrete_behind(&self.connection(from, to))
    }

    fn save(&mut self) -> Result<(), String> {
        self.store
            .save(&self.plan)
            .map_err(|error| error.to_string())
    }

    /// States one modification and stores the plan. Only an element the
    /// sources declare may be modified: an element that lives only in the
    /// plan carries whatever the planner gave it, so the addition itself is
    /// what changes.
    fn plan_modification(&mut self, name: &str, kind: ModificationKind) -> Result<(), String> {
        let subject = self.boundary_id(name)?;
        let graph = self.graph.as_ref().ok_or("no project inspected yet")?;
        if graph.element(&subject).is_none() {
            return Err(format!(
                "{name} exists only in the plan; change the planned element itself"
            ));
        }
        self.plan.plan_modification(Modification {
            subject,
            kind,
            note: None,
        });
        self.save()
    }

    /// Takes one planned element back out of the plan, exactly as the shell
    /// erases one: the element, everything planned inside it, every planned
    /// relation touching them and the notes on them, then the view anew,
    /// then the plan on disk.
    fn erase_addition(&mut self, id: &ElementId) -> Result<(), String> {
        for change in self.plan.planned_addition_of_element(id, self.viewed()) {
            if let ProposedChange::AddElement(element) = &change {
                self.plan
                    .clear_annotation(&Subject::Element(element.id.clone()));
            }
            self.plan
                .retract(&change)
                .map_err(|error| error.to_string())?;
        }
        self.rebuild_view()?;
        self.save()
    }
}

impl ApplicationDriver for InProcessDriver {
    fn add_source_file(&mut self, path: &str, contents: &[u8]) {
        let path = SourcePath::new(path).expect("scenarios use valid source paths");
        self.sources.add_file(path, contents);
    }

    fn add_source_file_in_version(&mut self, version: &str, path: &str, contents: &[u8]) {
        let path = SourcePath::new(path).expect("scenarios use valid source paths");
        self.versioned_sources
            .entry(version.to_owned())
            .or_default()
            .add_file(path, contents);
    }

    fn inspect_project(&mut self) -> Result<(), String> {
        let inspection = inspect(&self.sources, &ANALYZERS).map_err(|error| error.to_string())?;
        // Inspecting a project is reading its present, so whatever comparison
        // stood before it ends here.
        self.comparing = None;
        self.viewed = Some(self.plan.viewed_architecture(&inspection.graph));
        self.graph = Some(inspection.graph);
        self.gaps = inspection.gaps;
        Ok(())
    }

    fn view_boundaries(&mut self) -> Result<(), String> {
        // Viewing the boundaries is reading one architecture, so the picture
        // leaves any comparison behind and shows the inspected project again.
        self.comparing = None;
        let mut cut = Cut::whole();
        // A fresh viewing drops the boxes opened or closed and the switches
        // set before it: those decisions answered the picture they were made
        // in. The scope stands through it: a viewing says how boxes are read,
        // never which box is read.
        let scope = self.cut.as_ref().and_then(|cut| cut.scope.clone());
        cut.focus(scope);
        self.cut = Some(cut);
        self.rebuild_view()
    }

    fn compare_versions(&mut self, before: &str, after: &str) -> Result<(), String> {
        let earlier = self.reading_of_version(before)?;
        let later = self.reading_of_version(after)?;
        self.comparing = Some(Comparing {
            comparison: Comparison::between(&earlier.graph, &later.graph),
            gaps: [
                (before.to_owned(), earlier.gaps),
                (after.to_owned(), later.gaps),
            ]
            .into(),
        });
        // A comparison starts from a whole picture of its own: the scope of
        // whatever stood before it named a box of another architecture.
        self.cut = Some(Cut::whole());
        self.rebuild_view()
    }

    fn analysis_gaps(&self) -> Vec<String> {
        // "Nothing was unreadable" is an answer about a project that was
        // read; about one that never was it would read as agreement.
        assert!(self.graph.is_some(), "no project is inspected");
        self.declared(&self.gaps)
    }

    fn analysis_gaps_in_version(&self, version: &str) -> Vec<String> {
        // The comparison the picture reads is what read the two versions, so
        // a version no comparison of it holds has nothing to say about
        // itself, and saying "nothing was unreadable" for it would read as
        // agreement.
        let gaps = self
            .comparing
            .as_ref()
            .and_then(|comparing| comparing.gaps.get(version))
            .unwrap_or_else(|| {
                panic!("no comparison in the picture has read the version {version}")
            });
        self.declared(gaps)
    }

    fn change_reading_of(&self, name: &str) -> Option<String> {
        let comparison = &self.comparing.as_ref()?.comparison;
        let id = self.boundary(name);
        let reading = *comparison
            .readings_at(&self.rendered(), &self.view().folded)
            .get(&id)?;
        Some(
            match reading {
                ElementChange::Added => "added",
                ElementChange::Removed => "removed",
                ElementChange::Modified => "modified",
            }
            .to_owned(),
        )
    }

    fn connection_reading_of(&self, from: &str, to: &str) -> Option<String> {
        let comparison = &self.comparing.as_ref()?.comparison;
        // The drawn connection stands for every dependency behind it, so it
        // reads as one only while all of them read alike.
        let behind = self.concrete_behind(from, to);
        let presences: Vec<Presence> = behind
            .iter()
            .map(|relation| comparison.presence_of_relation(relation))
            .collect::<Option<Vec<Presence>>>()?;
        if presences.is_empty() {
            return None;
        }
        let all = |presence: Presence| presences.iter().all(|held| *held == presence);
        Some(
            if all(Presence::OnlyAfter) {
                "added"
            } else if all(Presence::OnlyBefore) {
                "removed"
            } else if all(Presence::InBoth) {
                "unchanged"
            } else {
                "changed"
            }
            .to_owned(),
        )
    }

    fn open_all_boundaries(&mut self) -> Result<(), String> {
        // The frontier reaches every element of the architecture at once. A
        // flag on a leaf opens nothing, so the whole tree is the shortest way
        // to say "hold nothing back".
        let viewed = self.viewed.as_ref().ok_or("no project inspected yet")?;
        let open = viewed
            .elements()
            .map(|element| element.id.clone())
            .collect();
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        cut.open = open;
        self.rebuild_view()
    }

    fn switch_result(
        &mut self,
        analyzer: &str,
        kind: ResultKind,
        setting: Setting,
    ) -> Result<(), String> {
        let switch = Switch {
            analyzer: AnalyzerName::new(analyzer).map_err(|error| error.to_string())?,
            kind,
        };
        if !self.switchboard()?.switches().contains(&switch) {
            return Err(format!("{analyzer} offers no switch for {kind:?}"));
        }
        self.switch(|cut, _| cut.set(switch, setting))
    }

    fn switch_analyzer(&mut self, analyzer: &str, setting: Setting) -> Result<(), String> {
        let analyzer = AnalyzerName::new(analyzer).map_err(|error| error.to_string())?;
        if self.switchboard()?.switches_of(&analyzer).next().is_none() {
            return Err(format!("{analyzer} offers no switch"));
        }
        self.switch(|cut, board| cut.set_analyzer(board, &analyzer, setting))
    }

    fn switch_kind(&mut self, kind: ResultKind, setting: Setting) -> Result<(), String> {
        if !self
            .switchboard()?
            .switches()
            .iter()
            .any(|switch| switch.kind == kind)
        {
            return Err(format!("no analyzer offers a switch for {kind:?}"));
        }
        self.switch(|cut, board| cut.set_kind(board, kind, setting))
    }

    fn expand_boundary(&mut self, name: &str) -> Result<(), String> {
        self.step_boundary(name, Cut::expand)
    }

    fn expand_boundary_fully(&mut self, name: &str) -> Result<(), String> {
        let id = self.boundary_id(name)?;
        let view = self.view.as_ref().ok_or("no boundary view yet")?;
        // The walk reaches beneath the picture, so it reads the architecture
        // the view was cut from rather than the view itself.
        let viewed = self.viewed.as_ref().ok_or("no project inspected yet")?;
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        if !cut.expand_fully(view, viewed, &id) {
            return Err(format!("the boundary {name} opens no further"));
        }
        self.rebuild_view()
    }

    fn collapse_boundary(&mut self, name: &str) -> Result<(), String> {
        self.step_boundary(name, Cut::collapse)
    }

    fn focus_boundary(&mut self, name: &str) -> Result<(), String> {
        let id = self.boundary_id(name)?;
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        cut.focus(Some(id));
        self.rebuild_view()
    }

    fn unfocus(&mut self) {
        let Some(cut) = self.cut.as_mut() else {
            return;
        };
        cut.focus(None);
        // The picture built while scoped, so it builds unscoped.
        self.rebuild_view().expect("the whole picture builds");
    }

    fn boundary_names(&self) -> Vec<String> {
        self.view()
            .graph
            .elements()
            .map(|element| self.scenario_name(&element.id))
            .collect()
    }

    fn drawn_name_of(&self, name: &str) -> String {
        self.drawn(name).name().as_str().to_owned()
    }

    fn marks_of(&self, name: &str) -> Vec<String> {
        self.drawn(name)
            .marks()
            .iter()
            .map(|mark| format!("{} {}", mark.label.as_str(), mark.package.as_str()))
            .collect()
    }

    fn connections(&self) -> Vec<(String, String)> {
        self.view()
            .provenance
            .keys()
            .map(|relation| {
                (
                    self.scenario_name(&relation.from),
                    self.scenario_name(&relation.to),
                )
            })
            .collect()
    }

    fn dependency_kinds_of(&self, from: &str, to: &str) -> Option<BTreeSet<String>> {
        let behind = self.concrete_behind(from, to);
        if behind.is_empty() {
            return None;
        }
        let cut = self.cut.as_ref().expect("a boundary view is active");
        Some(
            behind
                .iter()
                .flat_map(|relation| self.viewed().origins(relation))
                .filter(|origin| cut.is_on(&Switch::of_origin(origin)))
                .map(|origin| spoken_dependency_kind(origin.kind).to_owned())
                .collect(),
        )
    }

    fn search(&self, query: &str) -> Vec<String> {
        find(self.viewed(), query)
            .iter()
            .map(|hit| self.scenario_name(hit.id()))
            .collect()
    }

    fn reveal_hit(&mut self, query: &str, hit: &str) -> Result<String, String> {
        let viewed = self.viewed.as_ref().ok_or("no project inspected yet")?;
        let taken = find(viewed, query)
            .into_iter()
            .find(|candidate| self.scenario_name(candidate.id()) == hit)
            .ok_or_else(|| format!("searching for {query} finds no {hit}"))?;
        let cut = self.cut.as_mut().ok_or("no boundary view yet")?;
        cut.reveal(viewed, &taken)
            .map_err(|error| error.to_string())?;
        self.rebuild_view()?;
        let shown = self
            .view()
            .box_showing(self.viewed(), taken.id())
            .ok_or_else(|| format!("the picture draws no box showing {hit}"))?;
        Ok(self.scenario_name(&shown))
    }

    fn sever_connection(&mut self, from: &str, to: &str) -> Result<(), String> {
        let concrete = self.concrete_behind(from, to);
        if concrete.is_empty() {
            return Err(format!("no connection goes from {from} to {to}"));
        }
        for relation in concrete {
            self.plan
                .propose(ProposedChange::RemoveRelation(relation))
                .map_err(|error| error.to_string())?;
        }
        self.save()
    }

    fn draw_connection(&mut self, from: &str, to: &str) -> Result<(), String> {
        let relation = self.connection(from, to);
        self.plan
            .propose(ProposedChange::AddRelation(relation))
            .map_err(|error| error.to_string())?;
        // The addition joins the viewed graph, so the picture rolls it up.
        self.rebuild_view()?;
        self.save()
    }

    fn annotate_connection(&mut self, from: &str, to: &str, note: &str) -> Result<(), String> {
        let concrete = self.concrete_behind(from, to);
        if concrete.is_empty() {
            return Err(format!("no connection goes from {from} to {to}"));
        }
        let note = Note::new(note).map_err(|error| error.to_string())?;
        // The note lands on every concrete dependency behind the rolled-up
        // connection, so it is findable at any cut that shows them.
        if matches!(self.plan.standing_of(&concrete), GroupStanding::Added) {
            for relation in concrete {
                self.plan
                    .explain(&ProposedChange::AddRelation(relation), Some(note.clone()))
                    .map_err(|error| error.to_string())?;
            }
        } else {
            for relation in concrete {
                if self.plan.plans_addition_of(&relation) {
                    continue;
                }
                self.plan
                    .annotate(Subject::Relation(relation), note.clone());
            }
        }
        self.save()
    }

    fn plan_element_removal(&mut self, name: &str) -> Result<(), String> {
        let id = self.boundary_id(name)?;
        if self.plan.plans_addition_of_element(&id) {
            return self.erase_addition(&id);
        }
        let graph = self.graph.as_ref().ok_or("no project inspected yet")?;
        for change in self.plan.removal_of_element(&id, graph) {
            self.plan
                .propose(change)
                .map_err(|error| error.to_string())?;
        }
        self.save()
    }

    fn restore_element(&mut self, name: &str) -> Result<(), String> {
        let id = self.boundary_id(name)?;
        let graph = self.graph.as_ref().ok_or("no project inspected yet")?;
        let planned = self.plan.planned_removal_of_element(&id, graph);
        if planned.is_empty() {
            return Err(format!("no removal is planned for {name}"));
        }
        for change in planned {
            self.plan
                .retract(&change)
                .map_err(|error| error.to_string())?;
        }
        self.save()
    }

    fn add_element_inside(
        &mut self,
        parent: &str,
        kind: PlannedKind,
        name: &str,
    ) -> Result<(), String> {
        let parent = self.boundary_id(parent)?;
        self.plan_addition(&parent, kind, name)
    }

    fn plan_rename(&mut self, name: &str, to: &str) -> Result<(), String> {
        let to = ElementName::new(to).map_err(|error| error.to_string())?;
        self.plan_modification(name, ModificationKind::Rename { to })
    }

    fn plan_split(&mut self, name: &str, parts: &[&str]) -> Result<(), String> {
        let named: Result<Vec<ElementName>, String> = parts
            .iter()
            .map(|part| ElementName::new(*part).map_err(|error| error.to_string()))
            .collect();
        let into = SplitParts::new(named?).map_err(|error| error.to_string())?;
        self.plan_modification(name, ModificationKind::Split { into })
    }

    fn plan_merge(&mut self, name: &str, into: &str) -> Result<(), String> {
        let with = self.boundary_id(into)?;
        self.plan_modification(name, ModificationKind::Merge { with })
    }

    fn plan_rework(&mut self, name: &str) -> Result<(), String> {
        self.plan_modification(name, ModificationKind::Rework)
    }

    fn discard_modification(&mut self, name: &str) -> Result<(), String> {
        let subject = self.boundary_id(name)?;
        if self.plan.modification_of(&subject).is_none() {
            return Err(format!("no modification is planned for {name}"));
        }
        self.plan.discard_modification(&subject);
        self.save()
    }

    fn modification_of(&self, name: &str) -> Option<String> {
        let subject = self.boundary(name);
        let modification = self.plan.modification_of(&subject)?;
        Some(match &modification.kind {
            ModificationKind::Rename { to } => format!("rename to {to}"),
            ModificationKind::Split { into } => format!(
                "split into {}",
                into.names()
                    .iter()
                    .map(ElementName::as_str)
                    .collect::<Vec<&str>>()
                    .join(", ")
            ),
            ModificationKind::Merge { with } => {
                format!("merge into {}", self.scenario_name(with))
            }
            ModificationKind::Rework => "rework".to_owned(),
        })
    }

    fn annotate_element(&mut self, name: &str, note: &str) -> Result<(), String> {
        let subject = self.boundary_id(name)?;
        let note = Note::new(note).map_err(|error| error.to_string())?;
        // A modified element is described by the note on its modification:
        // one remark about one element, wherever the plan carries it.
        if let Some(modification) = self.plan.modification_of(&subject) {
            let described = Modification {
                note: Some(note),
                ..modification.clone()
            };
            self.plan.plan_modification(described);
        } else {
            self.plan.annotate(Subject::Element(subject), note);
        }
        self.save()
    }

    fn note_on_element(&self, name: &str) -> Option<String> {
        let subject = self.boundary(name);
        match self.plan.modification_of(&subject) {
            Some(modification) => modification.note.as_ref(),
            None => self.plan.annotation_of(&Subject::Element(subject.clone())),
        }
        .map(|note| note.as_str().to_owned())
    }

    fn contents_of(&self, name: &str) -> Vec<String> {
        let id = self.boundary(name);
        self.view()
            .graph
            .relations()
            .filter(|relation| relation.kind == RelationKind::Contains && relation.from == id)
            .map(|relation| self.scenario_name(&relation.to))
            .collect()
    }

    fn element_removal_is_planned(&self, name: &str) -> bool {
        self.plan
            .removal_root_of(&self.boundary(name), self.viewed())
            .is_some()
    }

    fn element_addition_is_planned(&self, name: &str) -> bool {
        self.plan.plans_addition_of_element(&self.boundary(name))
    }

    fn removal_is_planned(&self, from: &str, to: &str) -> bool {
        let concrete = self.concrete_behind(from, to);
        matches!(self.plan.standing_of(&concrete), GroupStanding::Removed)
    }

    fn addition_is_planned(&self, from: &str, to: &str) -> bool {
        let concrete = self.concrete_behind(from, to);
        matches!(self.plan.standing_of(&concrete), GroupStanding::Added)
    }

    fn note_on_connection(&self, from: &str, to: &str) -> Option<String> {
        let concrete = self.concrete_behind(from, to);
        let standing = self.plan.standing_of(&concrete);
        concrete
            .iter()
            .find_map(|relation| match standing {
                GroupStanding::Added => self
                    .plan
                    .note_of(&ProposedChange::AddRelation(relation.clone())),
                GroupStanding::Removed => self
                    .plan
                    .note_of(&ProposedChange::RemoveRelation(relation.clone())),
                _ => self
                    .plan
                    .annotation_of(&Subject::Relation(relation.clone())),
            })
            .map(|note| note.as_str().to_owned())
    }

    fn saved_plan(&self) -> Option<Plan> {
        self.store.saved()
    }

    fn working_plan(&self) -> Plan {
        self.plan.clone()
    }
}

/// The driver answers about the box a scenario names, and about nothing
/// else. These pin the ways a name can fail to name one, which would
/// otherwise let a scenario pass while speaking about something it did not
/// say, and the one way a name reaches a box it does not spell out.
#[cfg(test)]
mod tests {
    use super::*;

    fn driven(files: &[(&str, &str)]) -> InProcessDriver {
        let mut driver = InProcessDriver::default();
        for (path, contents) in files {
            driver.add_source_file(path, contents.as_bytes());
        }
        driver.inspect_project().expect("the sources inspect");
        driver.view_boundaries().expect("the boundary view builds");
        driver.open_all_boundaries().expect("the boundaries open");
        driver
    }

    #[test]
    #[should_panic(expected = "answers for several boundaries")]
    fn a_name_two_declarations_of_one_file_answer_to_stops_the_scenario() {
        // An inline module and a function live in different namespaces, so
        // one file may give both the same name.
        let driver = driven(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "pub mod engine {}\npub fn engine() {}\n"),
        ]);

        let _ = driver.contents_of("engine in src/lib.rs");
    }

    #[test]
    #[should_panic(expected = "draws no boundary")]
    fn a_name_no_box_answers_to_stops_the_scenario() {
        let driver = driven(&[("README.md", "about")]);

        let _ = driver.modification_of("engine");
    }

    #[test]
    fn a_name_no_box_answers_to_fails_an_action() {
        let mut driver = driven(&[("README.md", "about")]);

        assert!(driver.plan_rework("engine").is_err());
    }

    #[test]
    fn any_directory_of_a_folded_chain_names_the_chain_box() {
        let driver = driven(&[("crates/app/README.md", "about")]);

        assert_eq!(driver.drawn_name_of("crates"), "crates/app");
        assert_eq!(driver.drawn_name_of("crates/app"), "crates/app");
        assert_eq!(driver.contents_of("crates"), ["crates/app/README.md"]);
    }

    #[test]
    fn the_root_is_named_by_a_dot_and_drawn_with_the_name_of_the_repository() {
        let driver = driven(&[("README.md", "about")]);

        assert_eq!(driver.drawn_name_of("."), "fixture");
        assert_eq!(driver.contents_of("."), ["README.md"]);
    }
}
