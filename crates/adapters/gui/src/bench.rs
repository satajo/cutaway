//! The bench: every action on an open project, timed on the reference
//! repository and read against the budget.
//!
//! The budget: no action on an open project takes more than half a second
//! on a repository of about 11,000 elements and 54,000 dependencies with
//! every box open, counting the frame that follows it, because that frame
//! routes the new picture's edges before the reader sees it.
//!
//! The bench drives the window itself, headless: the session methods the
//! panels and the canvas call, and then one whole frame of the window, the
//! same frame the desktop shell runs. Beside the budgeted actions it
//! reports, as information, the reading that happens in the background
//! when a project opens or a comparison reads its pair, and what one frame
//! costs in the states a reader holds for a while, against one frame at
//! 60 Hz.
//!
//! It is run by hand (`make bench`) in release, and fails when an action is
//! over the budget. Timing inside the check every change must pass would
//! slow that check and fail by chance, so the test is ignored there.

mod reference;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use cutaway_architecture::{
    ArchitectureGraph, ElementId, ElementKind, ElementName, PathSegment, RelationKind,
};
use cutaway_comparison::Comparison;
use cutaway_inspection::Inspection;
use cutaway_inspection::ports::progress::ProgressObserver;
use cutaway_inspection::ports::project_history::{Version, VersionId};
use cutaway_lenses::{Hit, ResultKind, find};
use cutaway_planning::{Note, Plan, PlannedKind, Subject, addition_of_element};
use eframe::egui;

use crate::compare::{self, CompareSession};
use crate::fixture::Nowhere;
use crate::layout;
use crate::minimap::Minimap;
use crate::project::{OpenProject, Project};
use crate::switches::Flip;
use crate::{CutawayApp, Mode, OpenProjectError, OpenedProject, Selection, Session};
use reference::Repository;

/// The longest one action on the open project may take.
const BUDGET: Duration = Duration::from_millis(500);

/// One frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The screen the window fills.
const SCREEN: egui::Vec2 = egui::vec2(1920.0, 1080.0);

const SEED: u64 = 0x5eed;

/// The packages the newest version changes: the last of each top-level
/// directory, which few other packages depend on.
const CHANGING: [usize; 4] = [11, 19, 27, 31];

/// The packages the bench acts on in Explore.
const SCOPED: usize = 0;
const HEAVY_PARTNER: usize = 1;
const NOTED: usize = 3;
const GROWN: usize = 4;
const LOCATED: usize = 5;
const ADDED_TO: usize = 6;
const ANNOTATED: usize = 7;
const PLANNED_AWAY: usize = 12;
const REMOVED: usize = 20;

#[test]
#[ignore = "a bench, run by hand through make bench"]
fn every_action_on_the_reference_project_answers_within_half_a_second() {
    let before = Repository::grown(SEED);
    let after = before.evolved(SEED + 1, &CHANGING);
    let mut report = Report::default();
    let mut window = open(&after, &before, &mut report);
    explore(&mut window, &after, &mut report);
    plan(&mut window, &after, &mut report);
    compare(&mut window, &before, &after, &mut report);
    explore_from_afar(&mut window, &mut report);
    report.print();
    let over = report.over();
    assert!(
        over == 0,
        "{over} actions take longer than {} ms",
        BUDGET.as_millis()
    );
}

/// The window with the newest version open, its first picture painted.
fn open(after: &Repository, before: &Repository, report: &mut Report) -> Window {
    let graph = after.graph();
    let versions = [("2222222", after.graph()), ("1111111", before.graph())];
    let elements = graph.elements().count();
    let dependencies = dependencies_of(&graph);
    let project = OpenedProject {
        version: VersionId::new(versions[0].0).unwrap(),
        plan: planned(after, &graph),
        graph,
        gaps: Vec::new(),
        store: Box::new(Nowhere),
        versions: versions
            .iter()
            .map(|(id, _)| Version {
                id: VersionId::new(*id).unwrap(),
                summary: format!("version {id}"),
            })
            .collect(),
        inspect_version: Box::new(move |asked: &VersionId, _: &dyn ProgressObserver| {
            let (_, graph) = versions
                .iter()
                .find(|(id, _)| asked.as_str() == *id)
                .expect("only the listed versions are asked for");
            Ok(Inspection {
                graph: graph.clone(),
                gaps: Vec::new(),
            })
        }),
    };
    let mut window = Window::new();
    let started = Instant::now();
    window.app.project = Project::Open(Box::new(OpenProject::new(project)));
    report.info(
        "open the project: OpenProject::new (background)",
        started.elapsed(),
        None,
    );
    let _ = writeln!(
        report.header,
        "Reference: {elements} elements, {dependencies} dependencies, {} packages.",
        after.package_count()
    );
    let first = window.frame();
    report.info("first frame of the first picture", first, Some(FRAME));
    window.settle();
    window
}

/// What the plan holds when the project opens: a large directory on its
/// way out, a few planned elements, and a few notes.
fn planned(repository: &Repository, graph: &ArchitectureGraph) -> Plan {
    let mut plan = Plan::new();
    for change in plan.removal_of_element(&repository.package(PLANNED_AWAY), graph) {
        plan.propose(change).unwrap();
    }
    let grown = repository.package(GROWN);
    let file = repository.declaring_file(ADDED_TO);
    let additions = [
        (grown.clone(), PlannedKind::Directory, "planned"),
        (
            ElementId::child(&grown, &PathSegment::new("planned").unwrap()),
            PlannedKind::File,
            "added.src",
        ),
        (file.clone(), PlannedKind::Type, "Planned"),
        (file, PlannedKind::Function, "planned"),
    ];
    for (parent, kind, name) in additions {
        let viewed = plan.viewed_architecture(graph);
        let name = ElementName::new(name).unwrap();
        for change in addition_of_element(&viewed, &parent, kind, &name).unwrap() {
            plan.propose(change).unwrap();
        }
    }
    let note = |text: &str| Note::new(text).unwrap();
    plan.annotate(
        Subject::Element(repository.package(ANNOTATED)),
        note("Owns the wire format."),
    );
    let relation = graph
        .relations()
        .find(|relation| relation.kind == RelationKind::DependsOn)
        .unwrap()
        .clone();
    plan.annotate(
        Subject::Relation(relation),
        note("Goes through the facade."),
    );
    plan
}

/// Opening, closing, switching, scoping and searching in Explore, and what
/// a frame costs while the reader looks at everything open.
fn explore(window: &mut Window, repository: &Repository, report: &mut Report) {
    let root = ElementId::root();
    report.budgeted(
        "open everything (expand_fully on the root)",
        window.act(|session| session.expand_fully(&root)),
    );
    let scene = window.session().scene.as_ref().unwrap();
    let _ = writeln!(
        report.header,
        "Everything open in Explore: {} boxes drawn, {} connections.",
        scene.view.graph.elements().count(),
        scene.edges.len()
    );
    let minimap = if window.minimap_shows() {
        "minimap showing"
    } else {
        "no minimap"
    };
    report.info(
        &format!("frame: everything open, nothing selected, {minimap}"),
        window.steady(),
        Some(FRAME),
    );
    let selected = repository.package(SCOPED);
    window.session().select(Some(Selection::Node(selected)));
    report.info("frame: a box selected", window.steady(), Some(FRAME));
    window.session().select(None);
    searching(window, report);

    let crates = repository.group("crates");
    report.budgeted(
        "close a large box (collapse a top-level directory)",
        window.act(|session| session.collapse(&crates)),
    );
    report.budgeted(
        "open it again (expand)",
        window.act(|session| session.expand(&crates)),
    );
    report.budgeted("close a layer", window.act(Session::close_layer));
    report.budgeted("open a layer", window.act(Session::open_layer));
    let imports = Flip::Kind(ResultKind::Imports);
    report.budgeted(
        "flip a switch (imports off)",
        window.act(|session| session.flip(&imports)),
    );
    report.budgeted(
        "flip it back (imports on)",
        window.act(|session| session.flip(&imports)),
    );
    let scope = repository.package(SCOPED);
    report.budgeted(
        "scope to a package (focus)",
        window.act(|session| session.focus(&scope)),
    );
    report.budgeted(
        "show everything again (unfocus)",
        window.act(Session::unfocus),
    );

    let package = repository.package(LOCATED);
    window.act(|session| session.collapse(&package));
    let (deep, name) = repository.deepest_declaration(LOCATED);
    let hit = hit_on(&window.session().viewed, &name, &deep);
    report.budgeted(
        "accept a search hit inside a closed package (locate)",
        window.act(|session| session.locate(&hit)),
    );
}

/// What a frame costs with the palette open and a query typed into it. The
/// query reaches the palette as typed text, and Enter accepts the top hit,
/// which proves the query arrived.
fn searching(window: &mut Window, report: &mut Report) {
    window.session().palette.open();
    window.frame();
    window.frame_with(vec![egui::Event::Text("load".to_owned())]);
    report.info(
        "frame: search palette open, \"load\" typed",
        window.steady(),
        Some(FRAME),
    );
    window.frame_with(vec![egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    window.settle();
    assert!(
        window.session().selection.is_some(),
        "the typed query found something to accept"
    );
    window.session().select(None);
}

/// The plan edits, with everything open but the two packages a heavy
/// connection runs between.
fn plan(window: &mut Window, repository: &Repository, report: &mut Report) {
    let ends = [
        repository.package(SCOPED),
        repository.package(HEAVY_PARTNER),
    ];
    for end in &ends {
        window.act(|session| session.collapse(end));
    }
    let heavy = window
        .session()
        .scene
        .as_ref()
        .unwrap()
        .edges
        .iter()
        .filter(|edge| ends.contains(&edge.relation.from) && ends.contains(&edge.relation.to))
        .max_by_key(|edge| edge.weight)
        .expect("the two packages are connected")
        .clone();
    let weight = heavy.weight;
    window
        .session()
        .select(Some(Selection::Edge(heavy.relation.clone())));
    report.info(
        &format!("frame: a connection of {weight} dependencies selected"),
        window.steady(),
        Some(FRAME),
    );
    window.session().note_draft = "Both sides go through the facade.".to_owned();
    report.budgeted(
        &format!("save a note on a connection of {weight} dependencies"),
        window.act(Session::save_note),
    );
    report.budgeted(
        &format!("sever a connection of {weight} dependencies"),
        window.act(|session| session.sever(&heavy.relation)),
    );
    for end in &ends {
        window.act(|session| session.expand(end));
    }
    let removed = repository.package(REMOVED);
    report.budgeted(
        "plan the removal of a package (plan_removal)",
        window.act(|session| session.plan_removal(&removed)),
    );
    window
        .session()
        .select(Some(Selection::Node(repository.package(NOTED))));
    window.session().note_draft = "Splits in two next quarter.".to_owned();
    report.budgeted("save a note on a box", window.act(Session::save_note));
    window.session().select(None);
}

/// The same kinds of action on the comparison of the two newest versions.
fn compare(window: &mut Window, before: &Repository, after: &Repository, report: &mut Report) {
    let comparison = Comparison::between(&before.graph(), &after.graph());
    let union = comparison.union();
    let hiding = compare::boundaries_hiding_changes(&comparison);
    let _ = writeln!(
        report.header,
        "Comparison: {} elements, {} dependencies in the union of both versions; \
         {} boundaries open on the changes.",
        union.elements().count(),
        dependencies_of(union),
        hiding.len()
    );
    window.app.mode = Mode::Compare;
    let started = Instant::now();
    window.comparison();
    report.info(
        "compare: read and stand the first pair (background)",
        started.elapsed(),
        None,
    );
    let first = window.frame();
    report.info("compare: first frame", first, Some(FRAME));
    window.settle();

    let hit = deepest_hidden(union, &hiding);
    report.budgeted(
        "compare: accept a search hit deep inside closed boxes",
        window.act_on_comparison(|comparison| comparison.locate(&hit)),
    );
    let closed = largest_closed(union, &hiding);
    report.budgeted(
        "compare: open a large closed box (expand)",
        window.act_on_comparison(|comparison| comparison.expand(&closed)),
    );
    let root = ElementId::root();
    report.budgeted(
        "compare: open everything (expand_fully on the root)",
        window.act_on_comparison(|comparison| comparison.expand_fully(&root)),
    );
    window.comparison().deselect();
    report.info(
        "compare frame: everything open, nothing selected",
        window.steady(),
        Some(FRAME),
    );
    report.budgeted(
        "compare: close a layer",
        window.act_on_comparison(CompareSession::close_layer),
    );
    report.budgeted(
        "compare: open a layer",
        window.act_on_comparison(CompareSession::open_layer),
    );
    window.act_on_comparison(CompareSession::close_layer);
    report.budgeted(
        "compare: focus the changes",
        window.act_on_comparison(CompareSession::focus_changes),
    );
    window.act_on_comparison(|comparison| comparison.expand_fully(&root));
    let imports = Flip::Kind(ResultKind::Imports);
    report.budgeted(
        "compare: flip a switch (imports off)",
        window.act_on_comparison(|comparison| comparison.flip(&imports)),
    );
    report.budgeted(
        "compare: flip it back (imports on)",
        window.act_on_comparison(|comparison| comparison.flip(&imports)),
    );
    window.app.mode = Mode::Explore;
    window.settle();
}

/// What a frame costs with everything open and the camera fitted as far
/// out as a fit goes.
fn explore_from_afar(window: &mut Window, report: &mut Report) {
    window.session().refit();
    window.settle();
    let minimap = if window.minimap_shows() {
        "minimap showing"
    } else {
        "no minimap"
    };
    report.info(
        &format!("frame: everything open, camera fitted (Home), {minimap}"),
        window.steady(),
        Some(FRAME),
    );
}

/// A hit on the declaration the comparison hides under the most closed
/// boxes.
fn deepest_hidden(union: &ArchitectureGraph, hiding: &BTreeSet<ElementId>) -> Hit {
    let closed_above = |id: &ElementId| {
        union
            .ancestors_of(id)
            .take_while(|frame| !hiding.contains(*frame))
            .count()
    };
    let deepest = union
        .elements()
        .filter(|element| element.analyzer().is_some())
        .max_by_key(|element| closed_above(&element.id))
        .expect("the union holds declarations");
    hit_on(union, deepest.name().as_str(), &deepest.id)
}

/// The largest directory the comparison draws closed: one the changes do
/// not open, standing in one they do.
fn largest_closed(union: &ArchitectureGraph, hiding: &BTreeSet<ElementId>) -> ElementId {
    let weights = layout::concept_weights(union);
    union
        .elements()
        .filter(|element| element.kind() == ElementKind::Directory)
        .filter(|element| !hiding.contains(&element.id))
        .filter(|element| {
            union
                .container_of(&element.id)
                .is_some_and(|frame| hiding.contains(frame))
        })
        .max_by_key(|element| weights.get(&element.id))
        .expect("some directory stands closed")
        .id
        .clone()
}

fn hit_on(graph: &ArchitectureGraph, query: &str, target: &ElementId) -> Hit {
    find(graph, query)
        .into_iter()
        .find(|hit| hit.id() == target)
        .expect("the declaration answers by its name")
}

fn dependencies_of(graph: &ArchitectureGraph) -> usize {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .count()
}

/// The window, run headless one frame at a time.
struct Window {
    context: egui::Context,
    /// The time the next frame reads, in seconds.
    clock: f64,
    app: CutawayApp,
}

/// One action, and the frame that shows its answer.
#[derive(Debug, Clone, Copy)]
struct Timed {
    action: Duration,
    frame: Duration,
}

impl Window {
    fn new() -> Self {
        Self {
            context: egui::Context::default(),
            clock: 0.0,
            app: CutawayApp::new(Box::new(|_, _| {
                Err(OpenProjectError::Repository {
                    source: "the bench opens its project itself".into(),
                })
            })),
        }
    }

    fn frame(&mut self) -> Duration {
        self.frame_with(Vec::new())
    }

    fn frame_with(&mut self, events: Vec<egui::Event>) -> Duration {
        self.clock += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(self.clock),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let started = Instant::now();
        let output = self.context.run_ui(input, |ui| app.frame(ui));
        let _ = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        started.elapsed()
    }

    /// Lets every journey of the camera land. A journey starts its clock on
    /// the first frame that draws it, so one frame launches whatever was
    /// sent and a second frame, past the journey's length, lands it.
    fn settle(&mut self) {
        for _ in 0..2 {
            self.clock += 1.0;
            self.frame();
        }
        if matches!(self.app.mode, Mode::Explore) {
            assert!(
                self.session().camera.bound_for().is_none(),
                "the camera has landed"
            );
        }
    }

    /// The median of a few frames in a state that stands, after one frame
    /// that brings everything kept between frames up to date.
    fn steady(&mut self) -> Duration {
        self.frame();
        let mut frames: Vec<Duration> = (0..5).map(|_| self.frame()).collect();
        frames.sort();
        frames[frames.len() / 2]
    }

    /// Times one act on the explored session and the frame after it. An act
    /// that painted no new picture, or that the plan refused, measured
    /// something other than what it names, so it stops the bench.
    fn act(&mut self, act: impl FnOnce(&mut Session)) -> Timed {
        let session = self.session();
        let generation = session.generation;
        let started = Instant::now();
        act(session);
        let action = started.elapsed();
        let session = self.session();
        assert!(
            session.generation > generation,
            "the act painted a new picture"
        );
        assert_eq!(session.status, None, "the act was carried out");
        self.answer(action)
    }

    /// Times one act on the comparison and the frame after it. An act that
    /// painted no new picture measured something other than what it names,
    /// so it stops the bench.
    fn act_on_comparison(&mut self, act: impl FnOnce(&mut CompareSession)) -> Timed {
        let comparison = self.comparison();
        let painted = comparison.painted();
        let started = Instant::now();
        act(comparison);
        let action = started.elapsed();
        assert!(
            self.comparison().painted() > painted,
            "the act painted a new picture"
        );
        self.answer(action)
    }

    fn answer(&mut self, action: Duration) -> Timed {
        let frame = self.frame();
        self.settle();
        Timed { action, frame }
    }

    fn session(&mut self) -> &mut Session {
        self.app.project.session_mut().expect("the project is open")
    }

    /// The comparison, asked for the first time it is asked for, once its
    /// reading has ended.
    fn comparison(&mut self) -> &mut CompareSession {
        let context = self.context.clone();
        let _ = self.app.project.comparing(&context);
        while self.app.project.reading_versions().is_some() {
            std::thread::sleep(Duration::from_millis(1));
            self.app.project.take_compared();
        }
        self.app
            .project
            .comparing(&context)
            .and_then(|(_, comparing)| comparing.standing_mut())
            .expect("the comparison stands")
    }

    fn minimap_shows(&mut self) -> bool {
        let session = self.session();
        let (Ok(scene), Some(camera)) = (&session.scene, session.camera.now()) else {
            return false;
        };
        Minimap::of(scene.world, session.viewport, camera).is_some()
    }
}

/// What the bench measured, line by line.
#[derive(Default)]
struct Report {
    header: String,
    lines: Vec<Line>,
}

struct Line {
    name: String,
    took: Duration,
    /// The action and the frame after it, for a budgeted action.
    split: Option<Timed>,
    limit: Limit,
}

enum Limit {
    /// Held to the budget: over it fails the bench.
    Budget,
    /// Reported only, beside what it is read against, if anything.
    Info(Option<Duration>),
}

impl Report {
    fn budgeted(&mut self, name: &str, timed: Timed) {
        self.lines.push(Line {
            name: name.to_owned(),
            took: timed.action + timed.frame,
            split: Some(timed),
            limit: Limit::Budget,
        });
    }

    fn info(&mut self, name: &str, took: Duration, against: Option<Duration>) {
        self.lines.push(Line {
            name: name.to_owned(),
            took,
            split: None,
            limit: Limit::Info(against),
        });
    }

    fn over(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| matches!(line.limit, Limit::Budget) && line.took > BUDGET)
            .count()
    }

    fn print(&self) {
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        println!();
        print!("{}", self.header);
        println!(
            "Budget: {} ms per action, its next frame included. One frame at 60 Hz: {:.1} ms.",
            BUDGET.as_millis(),
            ms(FRAME)
        );
        println!();
        println!(
            "{:<62} {:>10}  {:<30} {:>9}  verdict",
            "", "total ms", "action + next frame", "limit ms"
        );
        for line in &self.lines {
            let split = line.split.map_or_else(String::new, |timed| {
                format!("{:.1} + {:.1}", ms(timed.action), ms(timed.frame))
            });
            let (limit, verdict) = match line.limit {
                Limit::Budget if line.took > BUDGET => (format!("{:.0}", ms(BUDGET)), "OVER"),
                Limit::Budget => (format!("{:.0}", ms(BUDGET)), "OK"),
                Limit::Info(Some(against)) => (format!("{:.1}", ms(against)), "info"),
                Limit::Info(None) => ("-".to_owned(), "info"),
            };
            println!(
                "{:<62} {:>10.1}  {:<30} {:>9}  {verdict}",
                line.name,
                ms(line.took),
                split,
                limit
            );
        }
        println!();
    }
}
