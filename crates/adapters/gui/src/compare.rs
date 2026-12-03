//! Compare mode: two versions of one project in a single picture.
//!
//! The reader names a before and an after version. The picture lays out the
//! union of the two architectures, so a boundary takes a box wherever
//! either version has something to say, and every box and every connection
//! then reads as what happened to it between the two.
//!
//! The paint is the same visual language the plan speaks in: green for what
//! arrives, red for what goes, amber for a boundary that stands in both
//! versions and changes inside itself. The mode is what says which story
//! the colours tell - in Explore they are what the reader intends, here
//! they are what the history records - so one visual language reads both
//! pictures.
//!
//! Nothing here edits. A comparison is a reading of what already happened,
//! and the plan stays out of it.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{ArchitectureGraph, ElementId, Relation, RelationKind};
use cutaway_comparison::{Comparison, ElementChange, Presence};
use cutaway_inspection::ports::project_history::{Version, VersionId};
use cutaway_inspection::{DeclaredGap, Inspection};
use cutaway_lenses::{BoundaryView, Cut, Hit, Switchboard, boundary_view};
use eframe::egui::{self, Rect};

use crate::camera::{self, Camera};
use crate::canvas::{self, CanvasAction, Content, EdgeStatus, EdgeVisual, NodeStatus};
use crate::focus::Containment;
use crate::label::{Labels, Renames};
use crate::layout::FileCounts;
use crate::palette::Palette;
use crate::{
    InspectVersionError, Scene, Selection, VersionInspector, glyph, inspector, layout, palette,
    subject_of, switches, whole_reason,
};

/// How many characters of a version id name it in the interface: enough to
/// tell the versions of one project apart, and the same prefix the reader
/// reads in their own log.
const SHORT_ID: usize = 7;

/// The versions of the open project, and the way to read the architecture
/// of one.
///
/// The shell holds this beside the comparison rather than inside it: the
/// history answers for the whole project and outlives every pair the reader
/// puts against each other.
pub(crate) struct History {
    versions: Vec<Version>,
    inspect: VersionInspector,
}

impl History {
    pub(crate) fn new(versions: Vec<Version>, inspect: VersionInspector) -> Self {
        Self { versions, inspect }
    }
}

/// One comparison in front of the reader: the pair, the architectures
/// behind it, and everything that paints the picture of the difference.
pub(crate) struct CompareSession {
    before: VersionId,
    after: VersionId,
    /// The reading of every version read so far: its architecture, and
    /// everywhere the analyzers could not read what its sources hold. A
    /// version costs one inspection of its whole source tree, so a picker
    /// flipped back to a version already read answers from here. The gaps
    /// travel with the graph they qualify, because a graph is only ever as
    /// complete as the reading that produced it.
    readings: BTreeMap<VersionId, Inspection>,
    comparison: Comparison,
    /// Where the picture cuts the union: the frontier of open boundaries
    /// and the switches that are off. Element ids hold across versions, so
    /// a cut made against one pair still names boundaries of the next.
    cut: Cut,
    /// The switches the union offers.
    board: Switchboard,
    scene: Result<Scene, String>,
    /// How many scenes this comparison has built. Every rebuild raises it,
    /// and the number rides along in the scene it produced.
    generation: u64,
    strokes: canvas::Strokes,
    /// Contained-concept counts from the union; they size the boxes.
    weights: BTreeMap<ElementId, usize>,
    /// The files beneath every element of the union, so the files of both
    /// versions count and a moved file counts twice, as the picture draws
    /// it; a closed directory writes its count.
    counts: FileCounts,
    /// A comparison renames nothing: renaming is a plan's act, and the plan
    /// stays out of this picture. The labels and the layout still ask for
    /// renames, so the empty set stands here.
    renames: Renames,
    camera: Camera,
    /// The screen rectangle the canvas painted into last, recorded so a
    /// search can reveal what it found inside it.
    viewport: Rect,
    selection: Option<Selection>,
    status: Option<String>,
    /// Searching the whole union by name, whatever the picture shows.
    palette: Palette,
}

impl CompareSession {
    /// Compares the two newest versions of a project. Refused only where
    /// the history lists no version at all: without one there is nothing to
    /// name in a picker, let alone a pair.
    pub(crate) fn build(history: &History) -> Result<Self, String> {
        let (before, after) = default_pair(&history.versions)
            .ok_or_else(|| "this project lists no version to compare".to_owned())?;
        let mut session = Self {
            before,
            after,
            readings: BTreeMap::new(),
            // An empty comparison stands until the pair below is read; a
            // version costs an inspection, and one code path reads them.
            comparison: Comparison::between(&ArchitectureGraph::new(), &ArchitectureGraph::new()),
            cut: Cut::whole(),
            board: Switchboard::default(),
            scene: Err("not built yet".to_owned()),
            generation: 0,
            strokes: canvas::Strokes::default(),
            weights: BTreeMap::new(),
            counts: FileCounts::default(),
            renames: Renames::default(),
            camera: Camera::default(),
            viewport: Rect::NOTHING,
            selection: None,
            status: None,
            palette: Palette::default(),
        };
        session.retarget(history);
        Ok(session)
    }

    /// Whether the search palette holds the keyboard.
    pub(crate) fn searching(&self) -> bool {
        self.palette.is_open()
    }

    /// Reads the pair the pickers name and paints it, keeping whatever the
    /// reader opened: element ids derive from the sources alone, so the
    /// boundaries opened against one pair name the same boundaries of the
    /// next.
    fn retarget(&mut self, history: &History) {
        let before = self.before.clone();
        let after = self.after.clone();
        self.status = (before == after).then(|| {
            "Both pickers name one version; the picture shows it against itself.".to_owned()
        });
        if let Err(error) = self
            .read(history, &before)
            .and_then(|()| self.read(history, &after))
        {
            // The picture cannot stand without both versions, so where it
            // would have stood the reader meets the whole failure instead -
            // the step that stopped, and every cause under it.
            self.scene = Err(whole_reason(&error));
            self.selection = None;
            return;
        }
        self.comparison =
            Comparison::between(&self.readings[&before].graph, &self.readings[&after].graph);
        self.weights = layout::concept_weights(self.comparison.union());
        self.counts = FileCounts::of(self.comparison.union());
        self.board = Switchboard::of(self.comparison.union());
        // The pair was named to see what changed between it, so the
        // boundaries hiding a change open by themselves. The reader closes
        // what they do not care for, and the Focus changes button reopens.
        self.cut
            .open
            .extend(boundaries_hiding_changes(&self.comparison));
        self.repaint();
        // A new pair lays the world out anew, so the old camera coordinates
        // point at arbitrary content: only a fresh fit shows the picture the
        // reader asked for.
        self.refit();
    }

    /// Reads the architecture of one version, unless it is already read.
    fn read(&mut self, history: &History, id: &VersionId) -> Result<(), InspectVersionError> {
        if self.readings.contains_key(id) {
            return Ok(());
        }
        self.readings.insert(id.clone(), (history.inspect)(id)?);
        Ok(())
    }

    /// The sides of the pair the analyzers could not read in full, the
    /// before first, each with what they could not read.
    ///
    /// A side is named as the reader names it - by the picker it stands
    /// under, and by the version that picker holds - because a warning that
    /// named the version alone would leave them matching ids against a
    /// heading that has scrolled away.
    ///
    /// Where both pickers name one version the two sides are one: the
    /// picture shows that version against itself, so calling the reading a
    /// before or an after would invent a difference between it and itself.
    ///
    /// Each side declares the gaps of the analyzers not wholly off in the
    /// comparison's cut, as a picture declares its own.
    fn partial_reads(&self) -> Vec<(String, Vec<DeclaredGap>)> {
        let sides = if self.before == self.after {
            vec![("Both sides", &self.before)]
        } else {
            vec![("Before", &self.before), ("After", &self.after)]
        };
        sides
            .into_iter()
            .filter_map(|(picker, id)| {
                let gaps = crate::declared(&self.readings.get(id)?.gaps, &self.cut, &self.board);
                (!gaps.is_empty()).then(|| (format!("{picker} ({})", short(id)), gaps))
            })
            .collect()
    }

    /// Paints the union at the current cut, leaving the camera where it is.
    /// Whatever the new picture no longer shows drops out of the selection.
    fn repaint(&mut self) {
        self.generation += 1;
        let generation = self.generation;
        let comparison = &self.comparison;
        let weights = &self.weights;
        let counts = &self.counts;
        let renames = &self.renames;
        self.scene = boundary_view(comparison.union(), &self.cut)
            .map_err(|error| error.to_string())
            .map(|view| {
                let layout = layout::compute(&view.graph, weights, counts, renames);
                Scene {
                    generation,
                    containment: Containment::of(&view.graph),
                    edges: edge_visuals(&view, comparison),
                    nodes: node_statuses(&view, comparison),
                    world: canvas::world_bounds(&layout),
                    view,
                    layout,
                }
            });
        let dropped = self
            .selection
            .as_ref()
            .is_some_and(|selection| !self.shows_selection(selection));
        if dropped {
            self.selection = None;
        }
    }

    fn shows(&self, id: &ElementId) -> bool {
        self.scene
            .as_ref()
            .is_ok_and(|scene| scene.view.graph.element(id).is_some())
    }

    fn shows_selection(&self, selection: &Selection) -> bool {
        match selection {
            Selection::Node(id) => self.shows(id),
            Selection::Edge(relation) => self.shows(&relation.from) && self.shows(&relation.to),
        }
    }

    /// Carries out what a key or a toolbar button asked of the picture.
    fn obey(&mut self, request: switches::Request) {
        match request {
            switches::Request::Flip(flip) => self.flip(&flip),
            switches::Request::OpenLayer => self.open_layer(),
            switches::Request::CloseLayer => self.close_layer(),
        }
    }

    /// Flips the switches one act names.
    fn flip(&mut self, flip: &switches::Flip) {
        switches::flip(&mut self.cut, &self.board, flip);
        self.repaint();
    }

    /// Opens every boundary the picture offers to open.
    fn open_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.expand_frontier(&scene.view) {
            self.repaint();
        }
    }

    /// Closes the innermost open boundaries.
    fn close_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.collapse_frontier(&scene.view) {
            self.repaint();
        }
    }

    /// Opens the boundary, revealing one layer of its contents.
    fn expand(&mut self, id: &ElementId) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.expand(&scene.view, id) {
            self.repaint_holding(id);
        }
    }

    /// Opens every boundary that hides a change, so each arrival and each
    /// departure shows at its own level rather than as amber on an
    /// ancestor. The switches stand: a change of a switched-off declaration
    /// still reads on the nearest drawn boundary, because switching it off
    /// was the reader's own decision.
    fn focus_changes(&mut self) {
        let hiding = boundaries_hiding_changes(&self.comparison);
        let already = self.cut.open.len();
        self.cut.open.extend(hiding);
        if self.cut.open.len() > already {
            self.repaint();
        }
    }

    /// Opens the boundary and every boundary beneath it, down to the
    /// deepest frame. The walk reaches past what the picture draws, so it
    /// reads the union the lens cuts rather than the view cut from it.
    fn expand_fully(&mut self, id: &ElementId) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self
            .cut
            .expand_fully(&scene.view, self.comparison.union(), id)
        {
            self.repaint_holding(id);
        }
    }

    /// Paints the union anew with one box held where it stood on the
    /// screen, the rest of the picture taking its new place around it at
    /// once.
    fn repaint_holding(&mut self, id: &ElementId) {
        let before = self.box_of(id);
        self.repaint();
        if let (Some(before), Some(after)) = (before, self.box_of(id)) {
            self.camera.keep_in_place(before, after);
        }
    }

    /// Where the picture draws one box, in world coordinates.
    fn box_of(&self, id: &ElementId) -> Option<Rect> {
        self.scene.as_ref().ok()?.layout.rects.get(id).copied()
    }

    /// Travels until the whole subject of a selection stands in front of
    /// the reader.
    fn reveal(&mut self, selection: &Selection) {
        let (Some(at), Ok(scene)) = (self.camera.now(), &self.scene) else {
            // No camera yet means no frame has fitted the picture, and the
            // fit that comes shows everything anyway.
            return;
        };
        let Some(subject) = subject_of(&scene.layout, selection) else {
            return;
        };
        if let Some(moved) = camera::revealing(self.viewport, at, subject) {
            self.camera.fly(moved);
        }
    }

    /// Puts the whole picture back in front of the reader.
    fn refit(&mut self) {
        let (Some(_), Ok(scene)) = (self.camera.now(), &self.scene) else {
            return;
        };
        let world = scene.world;
        self.camera.fly(camera::fit(world, self.viewport));
    }

    /// Puts one hit of a search of the union in front of the reader: the cut
    /// reveals it as the lens rules, and the box showing it becomes the
    /// selection the camera moves to.
    fn locate(&mut self, hit: &Hit) {
        let before = self.cut.clone();
        if let Err(error) = self.cut.reveal(self.comparison.union(), hit) {
            self.status = Some(error.to_string());
            return;
        }
        if self.cut != before {
            self.repaint();
        }
        let Ok(scene) = &self.scene else {
            return;
        };
        let Some(found) = scene.view.box_showing(self.comparison.union(), hit.id()) else {
            return;
        };
        let selection = Selection::Node(found);
        self.selection = Some(selection.clone());
        self.reveal(&selection);
    }

    fn handle(&mut self, ui: &egui::Ui, action: CanvasAction) {
        match action {
            CanvasAction::Node(id) => self.selection = Some(Selection::Node(id)),
            // Opening a boundary answers the question the reader just asked
            // of it, so the boundary stays selected under the new picture.
            CanvasAction::Expand(id) => {
                self.selection = Some(Selection::Node(id.clone()));
                if ui.input(|input| input.modifiers.shift) {
                    self.expand_fully(&id);
                } else {
                    self.expand(&id);
                }
            }
            CanvasAction::Edge(relation) => self.selection = Some(Selection::Edge(relation)),
            CanvasAction::Background => self.selection = None,
        }
    }
}

/// The pair a comparison opens on: the newest version against the one
/// before it. A project with a single version compares it with itself, and
/// the picture then says nothing changed - which is the truth about it.
/// None while the history lists no version at all.
fn default_pair(versions: &[Version]) -> Option<(VersionId, VersionId)> {
    let after = versions.first()?;
    let before = versions.get(1).unwrap_or(after);
    Some((before.id.clone(), after.id.clone()))
}

/// Every boundary standing above a change: the frames to open so each
/// arrival, each departure, and each element changed inside shows at its
/// own level. A changed dependency counts through both of its endpoints -
/// a connection drawn between two surviving boundaries is as much a change
/// as a boundary of its own.
fn boundaries_hiding_changes(comparison: &Comparison) -> BTreeSet<ElementId> {
    let containment = Containment::of(comparison.union());
    let delta = comparison.delta();
    let changed = delta
        .added_elements
        .iter()
        .chain(&delta.removed_elements)
        .chain(&delta.changed_elements)
        .map(|element| &element.id)
        .chain(
            delta
                .added_relations
                .iter()
                .chain(&delta.removed_relations)
                .filter(|relation| relation.kind == RelationKind::DependsOn)
                .flat_map(|relation| [&relation.from, &relation.to]),
        );
    let mut above = BTreeSet::new();
    for id in changed {
        let mut current = id;
        while let Some(frame) = containment.parent(current) {
            // A frame already collected brought its own ancestors with it,
            // and the same check bounds the walk should containment cycle.
            if !above.insert(frame.clone()) {
                break;
            }
            current = frame;
        }
    }
    above
}

/// How each box of the picture reads. A box neither version changed stays
/// out of the answer, so the canvas paints it as the architecture has it.
fn node_statuses(view: &BoundaryView, comparison: &Comparison) -> BTreeMap<ElementId, NodeStatus> {
    let rendered: BTreeSet<ElementId> = view
        .graph
        .elements()
        .map(|element| element.id.clone())
        .collect();
    comparison
        .readings_at(&rendered, &view.folded)
        .into_iter()
        .map(|(id, change)| (id, paint_of(change)))
        .collect()
}

/// What one reading of a boundary paints as. The comparison's three
/// readings and the plan's three marks say the same three things - this
/// arrives, this goes, this stands and changes - so they wear one paint.
fn paint_of(change: ElementChange) -> NodeStatus {
    match change {
        ElementChange::Added => NodeStatus::Added,
        ElementChange::Removed => NodeStatus::Removed,
        ElementChange::Modified => NodeStatus::Modified,
    }
}

/// Every connection one frame draws, with what the two versions say about
/// each. A comparison carries no notes, so nothing is annotated.
fn edge_visuals(view: &BoundaryView, comparison: &Comparison) -> Vec<EdgeVisual> {
    view.provenance
        .keys()
        .map(|relation| {
            let concrete = view.concrete_behind(relation);
            EdgeVisual {
                relation: relation.clone(),
                status: status_of_group(comparison, &concrete),
                annotated: false,
                weight: concrete.len().max(1),
            }
        })
        .collect()
}

fn status_of_group(comparison: &Comparison, concrete: &BTreeSet<Relation>) -> EdgeStatus {
    let presences: Vec<Presence> = concrete
        .iter()
        .filter_map(|relation| comparison.presence_of_relation(relation))
        .collect();
    reading_of(&presences)
}

/// What a rendered connection says, read from where each dependency behind
/// it stands across the two versions.
///
/// A connection whose every dependency arrives is itself an arrival, and
/// one whose every dependency goes is itself a departure. A mix in which
/// anything goes wears the partial mark - the same mark a partly severed
/// connection wears in a plan, because both say "part of this leaves".
/// Everything else stands: dependencies added to a connection that already
/// ran do not change that it ran.
fn reading_of(presences: &[Presence]) -> EdgeStatus {
    let counted = |wanted: Presence| {
        presences
            .iter()
            .filter(|presence| **presence == wanted)
            .count()
    };
    let leaving = counted(Presence::OnlyBefore);
    let arriving = counted(Presence::OnlyAfter);
    let total = presences.len();
    if total > 0 && arriving == total {
        EdgeStatus::Drawn
    } else if total > 0 && leaving == total {
        EdgeStatus::Severed
    } else if leaving > 0 {
        EdgeStatus::PartiallySevered {
            severed: leaving,
            total,
        }
    } else {
        EdgeStatus::Existing
    }
}

/// What the toolbar offers about a comparison: which two versions it is
/// about, where the picture cuts them, the ways to move through it, and
/// what the pair itself is worth saying.
pub(crate) fn tools(ui: &mut egui::Ui, history: &History, session: &mut CompareSession) {
    ui.separator();
    let mut named_another = picker(ui, "Before", &history.versions, &mut session.before);
    named_another |= picker(ui, "After", &history.versions, &mut session.after);
    if named_another {
        session.retarget(history);
    }
    ui.separator();
    if let Some(request) = switches::layer_buttons(ui) {
        session.obey(request);
    }
    if ui
        .add_enabled(
            !session.comparison.delta().is_empty(),
            egui::Button::new("Focus changes"),
        )
        .on_hover_text(
            "Open every boundary that hides a change, so each arrival, \
             each departure, and each change inside shows at its own level.",
        )
        .on_disabled_hover_text("These versions hold no change to focus")
        .clicked()
    {
        session.focus_changes();
        session.refit();
    }
    let open = session
        .scene
        .as_ref()
        .map(|scene| scene.view.open.len())
        .unwrap_or_default();
    if let Some(standing) = switches::standing(open) {
        ui.label(egui::RichText::new(standing).weak().small());
    }
    ui.separator();
    if ui.button("Search (Ctrl+F)").clicked() {
        session.palette.open();
    }
    if ui
        .button("Fit (Home)")
        .on_hover_text(
            "Bring the whole picture back into the canvas. \
             Home, or a double click on the background.",
        )
        .clicked()
    {
        session.refit();
    }
    if let Some(status) = &session.status {
        ui.separator();
        ui.colored_label(ui.visuals().warn_fg_color, status);
    }
}

/// One version picker. Answers true where the reader named another version.
fn picker(ui: &mut egui::Ui, label: &str, versions: &[Version], chosen: &mut VersionId) -> bool {
    let mut named_another = false;
    egui::ComboBox::from_label(label)
        .selected_text(
            versions
                .iter()
                .find(|version| version.id == *chosen)
                .map_or_else(|| short(chosen), entry),
        )
        .show_ui(ui, |ui| {
            for version in versions {
                let picked = ui
                    .selectable_value(chosen, version.id.clone(), entry(version))
                    // The short id names the version everywhere; the whole
                    // one is what a reader pastes into their own tools.
                    .on_hover_text(version.id.as_str());
                named_another |= picked.changed();
            }
        });
    named_another
}

/// How one version reads in a picker: the short id the reader knows from
/// their own log, and what the version says about itself.
fn entry(version: &Version) -> String {
    let short = short(&version.id);
    if version.summary.is_empty() {
        short
    } else {
        format!("{short}  {}", version.summary)
    }
}

fn short(id: &VersionId) -> String {
    id.as_str().chars().take(SHORT_ID).collect()
}

/// The panel beside the comparison: what changed, about the whole picture
/// or about the one thing the reader selected. It only reads - a
/// comparison states what happened, and nothing here can answer back.
pub(crate) fn panel(ui: &mut egui::Ui, session: &mut CompareSession) {
    // A comparison reads every difference between the two sides as something
    // that happened, so a side read only in part invents history: what the
    // analyzers missed in the older version arrives out of nowhere, and what
    // they missed in the newer one leaves. Which side is thin therefore
    // stands above the story, named, before the reader reads a single change
    // out of it.
    let partial = session.partial_reads();
    for (side, gaps) in &partial {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{side}: {}", crate::partial_read(gaps)),
        );
    }
    if !partial.is_empty() {
        // The warning stands still while everything below it scrolls, and a
        // scrolling line meeting a standing one flush reads as a fault in
        // the painting.
        ui.separator();
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading(format!(
            "From {} to {}",
            short(&session.before),
            short(&session.after)
        ));
        match session.selection.clone() {
            None => whole_story(ui, session),
            Some(Selection::Node(id)) => boundary(ui, session, &id),
            Some(Selection::Edge(relation)) => connection(ui, session, &relation),
        }
        for (side, gaps) in &partial {
            crate::partial_read_files(
                ui,
                &format!("Where the reading of {side} stopped short:"),
                gaps,
            );
        }
    });
}

fn whole_story(ui: &mut egui::Ui, session: &CompareSession) {
    let delta = session.comparison.delta();
    let dependencies = |relations: &[Relation]| {
        relations
            .iter()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .count()
    };
    ui.label(format!(
        "{} boundaries arrive, {} leave, {} change inside; {} dependencies arrive, {} leave.",
        delta.added_elements.len(),
        delta.removed_elements.len(),
        delta.changed_elements.len(),
        dependencies(&delta.added_relations),
        dependencies(&delta.removed_relations),
    ));
    ui.separator();
    ui.label("Green arrives, red leaves, amber stands in both versions and changes inside.");
    ui.label("Select a boundary or a connection to read what happened to it.");
}

fn boundary(ui: &mut egui::Ui, session: &CompareSession, id: &ElementId) {
    let Ok(scene) = &session.scene else {
        return;
    };
    let labels = Labels::over(&scene.view.graph, &scene.containment, &session.renames);
    ui.label(labels.qualified(id));
    if let Some(element) = scene.view.graph.element(id) {
        inspector::marks(ui, element);
    }
    ui.separator();
    ui.label(told(scene.nodes.get(id).copied()));
}

/// What one box says about itself, in words.
fn told(status: Option<NodeStatus>) -> &'static str {
    match status {
        Some(NodeStatus::Added) => "Arrives: only the newer version has it.",
        Some(NodeStatus::Removed) => "Leaves: only the older version has it.",
        Some(NodeStatus::Modified) => {
            "Changes inside: it stands in both versions, and something beneath it arrived, \
             left or changed - or the boundary itself changed: its kind or its contents."
        }
        None => "Unchanged.",
    }
}

/// What happened to one drawn connection: how many of the dependencies
/// behind it arrive, leave and stay, and then each of them. A row leads to
/// the boundary its dependency's source shows up as, as a row in Explore
/// does.
fn connection(ui: &mut egui::Ui, session: &mut CompareSession, relation: &Relation) {
    let Ok(scene) = &session.scene else {
        return;
    };
    let labels = Labels::over(&scene.view.graph, &scene.containment, &session.renames);
    ui.label(format!(
        "{} {} {}",
        labels.qualified(&relation.from),
        glyph::OUTWARD,
        labels.qualified(&relation.to)
    ));
    ui.separator();
    let presences: Vec<Presence> = scene
        .view
        .concrete_behind(relation)
        .iter()
        .filter_map(|concrete| session.comparison.presence_of_relation(concrete))
        .collect();
    let counted = |wanted: Presence| {
        presences
            .iter()
            .filter(|presence| **presence == wanted)
            .count()
    };
    ui.label(format!(
        "{} dependencies arrive, {} leave, {} stay.",
        counted(Presence::OnlyAfter),
        counted(Presence::OnlyBefore),
        counted(Presence::InBoth),
    ));
    let rows = dependency_rows(&session.comparison, &scene.view, &session.cut, relation);
    if let Some(target) = inspector::concrete_dependencies(ui, &rows) {
        session.selection = Some(target.clone());
        session.reveal(&target);
    }
}

/// The concrete dependencies behind one drawn connection, each saying
/// whether it arrives, leaves or stays, in the paint the picture gives each,
/// and which kind it was read as in either version.
fn dependency_rows(
    comparison: &Comparison,
    view: &BoundaryView,
    cut: &Cut,
    relation: &Relation,
) -> Vec<inspector::Row> {
    let union = comparison.union();
    inspector::provenance_rows(
        view,
        union,
        &Labels::of(union),
        relation,
        cut,
        |dependency| fate_of(comparison.presence_of_relation(dependency)),
    )
}

/// What happened to one dependency between the two versions, as its row
/// says it. A dependency that stays wears no paint, as on the canvas.
fn fate_of(presence: Option<Presence>) -> inspector::Fate {
    match presence {
        Some(Presence::OnlyAfter) => inspector::Fate {
            word: Some("arrives"),
            ink: Some(canvas::DRAWN),
        },
        Some(Presence::OnlyBefore) => inspector::Fate {
            word: Some("leaves"),
            ink: Some(canvas::SEVERED),
        },
        Some(Presence::InBoth) => inspector::Fate {
            word: Some("stays"),
            ink: None,
        },
        None => inspector::Fate::default(),
    }
}

/// The boundary canvas of a comparison, and what a click on it does.
pub(crate) fn picture(ui: &mut egui::Ui, session: &mut CompareSession) {
    session.viewport = ui.max_rect();
    let scene = match &session.scene {
        Err(reason) => {
            ui.colored_label(ui.visuals().error_fg_color, reason.as_str());
            return;
        }
        Ok(scene) => scene,
    };
    let (selected_edge, selected_node) = match &session.selection {
        Some(Selection::Edge(relation)) => (Some(relation), None),
        Some(Selection::Node(id)) => (None, Some(id)),
        None => (None, None),
    };
    let action = canvas::show(
        ui,
        &Content {
            generation: scene.generation,
            view: &scene.view.graph,
            layout: &scene.layout,
            containment: &scene.containment,
            world: scene.world,
            edges: &scene.edges,
            nodes: &scene.nodes,
            renames: &session.renames,
            counts: &session.counts,
            selected_edge,
            selected_node,
            // Nothing is drawn in a comparison; there is no source to pick.
            draw_source: None,
        },
        &mut session.camera,
        &mut session.strokes,
    );
    if let Some(action) = action {
        session.handle(ui, action);
    }
}

/// The switch panel of the comparison, over its own cut.
pub(crate) fn switches(ui: &mut egui::Ui, session: &mut CompareSession) {
    if let Some(flip) = switches::panel(ui, &session.cut, &session.board) {
        session.flip(&flip);
    }
}

/// The search and the keys that stand over the comparison. Escape is not
/// among them: nothing here waits for a click, and nothing scopes the
/// picture, so there is nothing to step out of.
pub(crate) fn overlay(ctx: &egui::Context, session: &mut CompareSession) {
    let found = palette::show(
        ctx,
        &mut session.palette,
        session.comparison.union(),
        session.viewport,
    );
    if let Some(hit) = found {
        session.locate(&hit);
    }
    // The keys reach the picture only after the palette had every one of
    // this frame: an open palette answers to keys of its own.
    if session.palette.is_open() {
        return;
    }
    if let Some(request) = switches::requested(ctx, &session.board) {
        session.obey(request);
    }
    if camera::refit_requested(ctx) {
        session.refit();
    }
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{DependencyKind, DependencyOrigin};
    use cutaway_inspection::ports::source_analyzer::GapReason;
    use cutaway_inspection::ports::source_tree::SourcePath;

    use eframe::egui::emath::TSTransform;
    use eframe::egui::vec2;

    use super::*;
    use crate::fixture::{analyzer, graph_of as wired, id};
    use crate::label::{Aside, FileCount};

    fn opened(before: &ArchitectureGraph, after: &ArchitectureGraph) -> BTreeSet<ElementId> {
        boundaries_hiding_changes(&Comparison::between(before, after))
    }

    fn ids(ids: &[&str]) -> BTreeSet<ElementId> {
        ids.iter().map(|id| ElementId::new(*id).unwrap()).collect()
    }

    #[test]
    fn focusing_changes_opens_every_boundary_above_an_arrival() {
        let held = &[("root", "pkg"), ("pkg", "old")];
        let before = wired(&["root", "pkg", "old"], held, &[]);
        let after = wired(
            &["root", "pkg", "old", "new"],
            &[("root", "pkg"), ("pkg", "old"), ("pkg", "new")],
            &[],
        );
        assert_eq!(opened(&before, &after), ids(&["root", "pkg"]));
    }

    #[test]
    fn focusing_changes_opens_the_boundaries_that_held_a_departure() {
        let before = wired(
            &["root", "pkg", "old", "gone"],
            &[("root", "pkg"), ("pkg", "old"), ("pkg", "gone")],
            &[],
        );
        let after = wired(
            &["root", "pkg", "old"],
            &[("root", "pkg"), ("pkg", "old")],
            &[],
        );
        assert_eq!(opened(&before, &after), ids(&["root", "pkg"]));
    }

    #[test]
    fn focusing_changes_opens_the_boundaries_above_both_ends_of_a_drawn_dependency() {
        let elements = &["root", "a", "b", "a/x", "b/y"];
        let held = &[("root", "a"), ("root", "b"), ("a", "a/x"), ("b", "b/y")];
        let before = wired(elements, held, &[]);
        let after = wired(elements, held, &[("a/x", "b/y")]);
        assert_eq!(opened(&before, &after), ids(&["root", "a", "b"]));
    }

    #[test]
    fn focusing_changes_opens_nothing_where_nothing_changed() {
        let graph = wired(&["root", "pkg"], &[("root", "pkg")], &[]);
        assert!(opened(&graph, &graph).is_empty());
    }

    fn version(id: &str) -> Version {
        Version {
            id: VersionId::new(id).unwrap(),
            summary: format!("what {id} did"),
        }
    }

    fn pair(ids: &[&str]) -> Option<(String, String)> {
        let versions: Vec<Version> = ids.iter().map(|id| version(id)).collect();
        default_pair(&versions).map(|(before, after)| (before.to_string(), after.to_string()))
    }

    #[test]
    fn a_comparison_opens_on_the_newest_version_against_the_one_before_it() {
        assert_eq!(
            pair(&["third", "second", "first"]),
            Some(("second".to_owned(), "third".to_owned()))
        );
    }

    #[test]
    fn a_project_with_a_single_version_compares_it_with_itself() {
        assert_eq!(
            pair(&["only"]),
            Some(("only".to_owned(), "only".to_owned()))
        );
    }

    #[test]
    fn a_project_with_no_version_offers_no_pair() {
        assert_eq!(pair(&[]), None);
    }

    /// A history whose every version holds one file declaring one type, read
    /// in full except for the versions named here, each of which lost one
    /// file to a gap of the analyzer that read the type.
    fn history(versions: &[&str], thin: &[&str]) -> History {
        let thin: Vec<String> = thin.iter().map(|id| (*id).to_owned()).collect();
        History::new(
            versions.iter().map(|id| version(id)).collect(),
            Box::new(move |id: &VersionId| {
                let unreadable = DeclaredGap {
                    analyzer: analyzer(),
                    path: SourcePath::new("src/unreadable.rs").unwrap(),
                    reason: GapReason::NonUtf8Text,
                };
                Ok(Inspection {
                    graph: wired(
                        &["main.src", "main.src#type:Main"],
                        &[("main.src", "main.src#type:Main")],
                        &[],
                    ),
                    gaps: thin
                        .iter()
                        .any(|named| named == id.as_str())
                        .then_some(unreadable)
                        .into_iter()
                        .collect(),
                })
            }),
        )
    }

    /// The sides a comparison declares as read only in part, in the order it
    /// declares them.
    fn declared(history: &History) -> Vec<String> {
        CompareSession::build(history)
            .expect("the history lists a version")
            .partial_reads()
            .into_iter()
            .map(|(side, _)| side)
            .collect()
    }

    #[test]
    fn only_the_compared_side_read_in_part_is_declared_as_such() {
        assert_eq!(
            declared(&history(&["newer", "older"], &["older"])),
            ["Before (older)"],
            "a side is named by the picker the reader acts on, and by its version"
        );
        assert_eq!(
            declared(&history(&["newer", "older"], &["newer"])),
            ["After (newer)"]
        );
        assert!(declared(&history(&["newer", "older"], &[])).is_empty());
    }

    #[test]
    fn a_side_declares_no_gap_of_an_analyzer_switched_wholly_off() {
        let mut session = CompareSession::build(&history(&["newer", "older"], &["older"]))
            .expect("the history lists a version");
        session.flip(&switches::Flip::Analyzer(analyzer()));
        assert!(
            session.partial_reads().is_empty(),
            "with nothing of the analyzer in the picture, nothing of it is missing"
        );
    }

    #[test]
    fn a_pair_thin_on_both_sides_declares_the_before_first() {
        assert_eq!(
            declared(&history(&["newer", "older"], &["older", "newer"])),
            ["Before (older)", "After (newer)"]
        );
    }

    #[test]
    fn one_version_compared_with_itself_declares_its_partial_reading_once() {
        assert_eq!(
            declared(&history(&["only"], &["only"])),
            ["Both sides (only)"],
            "neither picker holds a version the other does not, so neither side is the change"
        );
    }

    #[test]
    fn a_connection_whose_every_dependency_arrives_reads_as_arriving() {
        assert_eq!(
            reading_of(&[Presence::OnlyAfter, Presence::OnlyAfter]),
            EdgeStatus::Drawn
        );
    }

    #[test]
    fn a_connection_whose_every_dependency_leaves_reads_as_leaving() {
        assert_eq!(
            reading_of(&[Presence::OnlyBefore, Presence::OnlyBefore]),
            EdgeStatus::Severed
        );
    }

    #[test]
    fn a_connection_losing_part_of_its_dependencies_wears_the_partial_mark() {
        assert_eq!(
            reading_of(&[Presence::InBoth, Presence::OnlyBefore, Presence::OnlyAfter]),
            EdgeStatus::PartiallySevered {
                severed: 1,
                total: 3
            }
        );
    }

    #[test]
    fn a_connection_that_only_gains_dependencies_still_reads_as_standing() {
        assert_eq!(
            reading_of(&[Presence::InBoth, Presence::OnlyAfter]),
            EdgeStatus::Existing,
            "the connection already ran, and more traffic on it does not make it new"
        );
    }

    #[test]
    fn a_connection_neither_version_touched_reads_as_standing() {
        assert_eq!(
            reading_of(&[Presence::InBoth, Presence::InBoth]),
            EdgeStatus::Existing
        );
        assert_eq!(reading_of(&[]), EdgeStatus::Existing);
    }

    /// a ⊃ {a/one.rs, a/two.rs}, b ⊃ {b/one.rs, b/two.rs}, with the
    /// dependencies listed, each witnessed as the kinds listed beside it.
    fn witnessed(dependencies: &[(&str, &str, &[DependencyKind])]) -> ArchitectureGraph {
        let mut graph = wired(
            &["a", "b", "a/one.rs", "a/two.rs", "b/one.rs", "b/two.rs"],
            &[
                ("a", "a/one.rs"),
                ("a", "a/two.rs"),
                ("b", "b/one.rs"),
                ("b", "b/two.rs"),
            ],
            &[],
        );
        for (from, to, kinds) in dependencies {
            for kind in *kinds {
                graph
                    .record_dependency(
                        crate::fixture::id(from),
                        crate::fixture::id(to),
                        DependencyOrigin {
                            analyzer: analyzer(),
                            kind: *kind,
                        },
                    )
                    .unwrap();
            }
        }
        graph
    }

    /// The rows of the connection from a to b, between a version in which
    /// a/one.rs reaches b/one.rs as an import and a declared dependency and
    /// a/two.rs imports b/one.rs, and a version in which a/one.rs still
    /// reaches b/one.rs both ways and a/two.rs declares a dependency on
    /// b/two.rs instead.
    fn rows_from_a_to_b(cut: &Cut) -> Vec<(String, Option<egui::Color32>)> {
        const BOTH: &[DependencyKind] = &[DependencyKind::Import, DependencyKind::Declared];
        let before = witnessed(&[
            ("a/one.rs", "b/one.rs", BOTH),
            ("a/two.rs", "b/one.rs", &[DependencyKind::Import]),
        ]);
        let after = witnessed(&[
            ("a/one.rs", "b/one.rs", BOTH),
            ("a/two.rs", "b/two.rs", &[DependencyKind::Declared]),
        ]);
        let comparison = Comparison::between(&before, &after);
        let view = boundary_view(comparison.union(), cut).unwrap();
        let a_to_b = Relation {
            from: crate::fixture::id("a"),
            to: crate::fixture::id("b"),
            kind: RelationKind::DependsOn,
        };
        dependency_rows(&comparison, &view, cut, &a_to_b)
            .iter()
            .map(|row| (row.reading(), row.ink))
            .collect()
    }

    #[test]
    fn a_connection_lists_each_dependency_with_what_happened_to_it_and_its_kind() {
        let arrow = glyph::OUTWARD;
        let (a_one, a_two) = ("a/one.rs", "a/two.rs");
        let (b_one, b_two) = ("b/one.rs", "b/two.rs");
        assert_eq!(
            rows_from_a_to_b(&Cut::whole()),
            [
                (
                    format!("(stays) {a_one} {arrow} {b_one} (import, declared)"),
                    None
                ),
                (
                    format!("(leaves) {a_two} {arrow} {b_one} (import)"),
                    Some(canvas::SEVERED)
                ),
                (
                    format!("(arrives) {a_two} {arrow} {b_two} (declared)"),
                    Some(canvas::DRAWN)
                ),
            ],
            "each row wears the paint the canvas gives what happened to it"
        );
    }

    #[test]
    fn a_connection_lists_only_the_kinds_of_dependency_switched_on() {
        let mut cut = Cut::whole();
        cut.set(
            cutaway_lenses::Switch {
                analyzer: analyzer(),
                kind: cutaway_lenses::ResultKind::Imports,
            },
            cutaway_lenses::Setting::Off,
        );
        let arrow = glyph::OUTWARD;
        let (a_one, a_two) = ("a/one.rs", "a/two.rs");
        let (b_one, b_two) = ("b/one.rs", "b/two.rs");
        assert_eq!(
            rows_from_a_to_b(&cut),
            [
                (format!("(stays) {a_one} {arrow} {b_one} (declared)"), None),
                (
                    format!("(arrives) {a_two} {arrow} {b_two} (declared)"),
                    Some(canvas::DRAWN)
                ),
            ],
            "the import that leaves is off, and the one that stays reads as declared alone"
        );
    }

    #[test]
    fn a_boundary_that_arrives_paints_as_an_addition() {
        assert_eq!(paint_of(ElementChange::Added), NodeStatus::Added);
    }

    #[test]
    fn a_boundary_that_leaves_paints_as_a_removal() {
        assert_eq!(paint_of(ElementChange::Removed), NodeStatus::Removed);
    }

    #[test]
    fn a_boundary_that_changes_inside_paints_as_a_modification() {
        assert_eq!(paint_of(ElementChange::Modified), NodeStatus::Modified);
    }

    #[test]
    fn opening_a_box_leaves_its_corner_where_it_stood_on_the_screen() {
        let history = History::new(
            vec![version("newer"), version("older")],
            Box::new(|_: &VersionId| {
                Ok(Inspection {
                    graph: wired(
                        &["a", "b", "a/one.rs", "a/two.rs", "b/one.rs"],
                        &[("a", "a/one.rs"), ("a", "a/two.rs"), ("b", "b/one.rs")],
                        &[("a/one.rs", "b/one.rs"), ("a/two.rs", "b/one.rs")],
                    ),
                    gaps: Vec::new(),
                })
            }),
        );
        let mut session = CompareSession::build(&history).expect("the history lists a version");
        let camera = session
            .camera
            .hold(TSTransform::new(vec2(-40.0, 25.0), 0.6));
        let before = session.box_of(&id("b")).expect("the picture draws the box");

        session.expand(&id("b"));

        let after = session
            .box_of(&id("b"))
            .expect("the picture still draws the box");
        assert_ne!(
            before.min, after.min,
            "the new layout moves the box in the world"
        );
        let held = session.camera.now().expect("the camera still stands");
        assert!(
            (held.scaling - camera.scaling).abs() < f32::EPSILON,
            "the magnification stays"
        );
        let (old, new) = (camera.mul_pos(before.min), held.mul_pos(after.min));
        assert!(
            (old - new).length() < 0.01,
            "the opened box stays under the reader's eye: {old:?} against {new:?}"
        );
    }

    #[test]
    fn a_file_moved_between_versions_counts_twice_in_its_closed_parent() {
        let history = History::new(
            vec![version("newer"), version("older")],
            Box::new(|version: &VersionId| {
                let folder = if version.as_str() == "older" {
                    "x"
                } else {
                    "y"
                };
                let file = format!("a/{folder}/one.rs");
                let directory = format!("a/{folder}");
                Ok(Inspection {
                    graph: wired(
                        &["a", &directory, &file],
                        &[("a", &directory), (&directory, &file)],
                        &[],
                    ),
                    gaps: Vec::new(),
                })
            }),
        );
        let session = CompareSession::build(&history).expect("the history lists a version");

        let label = Labels::of(session.comparison.union())
            .counting(&session.counts)
            .closed(&id("a"));

        assert_eq!(
            label.aside,
            Aside::Count(FileCount(2)),
            "one removal and one addition, as the picture draws the move"
        );
    }
}
