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
//!
//! A pair is read on a thread of its own, its first picture included, while
//! the rest of the window stays in use. Only the comparison's picture shows
//! the loader meanwhile, and the pickers wait until the reading has ended.
//! Every version read is kept by the history for the life of the project,
//! so no version is read twice.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cutaway_architecture::{Element, ElementId, Relation, RelationKind};
use cutaway_comparison::{Comparison, ElementChange, Presence};
use cutaway_inspection::ports::project_history::{Version, VersionId};
use cutaway_inspection::{DeclaredGap, Inspection};
use cutaway_lenses::{BoundaryView, Cut, Hit, Switchboard, boundary_view};
use eframe::egui::{self, Rect};

use crate::camera::{self, Camera};
use crate::canvas::{self, CanvasAction, Content, EdgeStatus, EdgeVisual, NodeStatus};
use crate::derived::Derived;
use crate::focus::Focus;
use crate::label::{Labels, Renames};
use crate::layout::FileCounts;
use crate::loader::{self, Progress, Reading};
use crate::minimap::Outline;
use crate::palette::Palette;
use crate::{
    Asked, Declaration, InspectVersionError, Scene, Selection, VersionInspector, focus_in, glyph,
    inspector, layout, palette, subject_of, switches, whole_reason,
};

/// How many characters of a version id name it in the interface: enough to
/// tell the versions of one project apart, and the same prefix the reader
/// reads in their own log.
const SHORT_ID: usize = 7;

/// The versions of the open project, the way to read the architecture of
/// one, and every reading taken so far.
///
/// The shell holds this beside the comparison rather than inside it: the
/// history answers for the whole project and outlives every pair the reader
/// puts against each other.
pub(crate) struct History {
    versions: Vec<Version>,
    /// Shared with the thread that reads a pair.
    inspect: Arc<VersionInspector>,
    /// The reading of every version read so far: its architecture, and
    /// everywhere the analyzers could not read what its sources hold. A
    /// version costs one inspection of its whole source tree, so it is read
    /// once for the life of the project, and every pair that names it again
    /// shares this reading. The gaps travel with the graph they qualify,
    /// because a graph is only ever as complete as the reading that produced
    /// it.
    readings: BTreeMap<VersionId, Arc<Inspection>>,
}

impl History {
    pub(crate) fn new(versions: Vec<Version>, inspect: VersionInspector) -> Self {
        Self {
            versions,
            inspect: Arc::new(inspect),
            readings: BTreeMap::new(),
        }
    }

    /// Keeps a reading of one version taken outside the comparison, so no
    /// pair that names the version reads it again.
    pub(crate) fn keep(&mut self, version: VersionId, reading: Arc<Inspection>) {
        self.readings.insert(version, reading);
    }

    /// Everything the reading of a pair works from: the readings of the pair
    /// held already, shared rather than copied.
    fn order(&self, pair: Pair<VersionId>, carried: Carried) -> Order {
        let held = [&pair.before, &pair.after]
            .into_iter()
            .filter_map(|id| Some((id.clone(), Arc::clone(self.readings.get(id)?))))
            .collect();
        Order {
            labels: Pair {
                before: picked_as(&self.versions, &pair.before),
                after: picked_as(&self.versions, &pair.after),
            },
            pair,
            held,
            carried,
        }
    }
}

/// The two versions a comparison puts against each other, or what stands
/// for each of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pair<T> {
    pub(crate) before: T,
    pub(crate) after: T,
}

/// What a comparison has built up that the next pair goes on with: where
/// the picture cuts the union, and what the reader selected. Element ids
/// derive from the sources alone, so both name the same boundaries in the
/// next pair.
#[derive(Clone)]
struct Carried {
    cut: Cut,
    selection: Option<Selection>,
}

impl Default for Carried {
    fn default() -> Self {
        Self {
            cut: Cut::whole(),
            selection: None,
        }
    }
}

/// Everything the reading of one pair works from, handed whole to the
/// thread that reads it.
struct Order {
    pair: Pair<VersionId>,
    /// The readings of the pair the history holds already.
    held: BTreeMap<VersionId, Arc<Inspection>>,
    /// How the pickers name each version of the pair.
    labels: Pair<String>,
    carried: Carried,
}

/// What the reading of one pair hands back once it has ended.
pub(crate) struct PairRead {
    /// The versions it read, for the history to keep. A version read before
    /// the other failed is among them.
    fresh: Vec<(VersionId, Arc<Inspection>)>,
    outcome: Result<CompareSession, Box<Unread>>,
}

/// A pair that could not be read: why, and what the comparison had built
/// up, kept for the next pair the reader names.
pub(crate) struct Unread {
    pair: Pair<VersionId>,
    reason: String,
    carried: Carried,
}

/// A pair being read on a thread of its own.
pub(crate) struct PairReading {
    pair: Pair<VersionId>,
    job: Reading<PairRead>,
}

/// The comparison of an open project, from the first frame that shows
/// Compare on.
pub(crate) enum Comparing {
    /// The history lists no version, so there is nothing to name in a
    /// picker, let alone a pair.
    NoVersion,
    /// The pair is read in the background. No picture stands meanwhile,
    /// and the pickers wait.
    Reading(Box<PairReading>),
    Standing(Box<CompareSession>),
    /// The pair named could not be read. The pickers answer, so the reader
    /// can name another.
    Unread(Box<Unread>),
}

/// The pickers do not answer: a pair is still being read, or the history
/// lists no version to name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PickersWait;

impl Comparing {
    /// The comparison as it stands when first asked for: the newest version
    /// against the one before it, being read.
    pub(crate) fn asked(history: &History, context: egui::Context) -> Self {
        match default_pair(&history.versions) {
            Some(pair) => Self::read(history, pair, Carried::default(), context),
            None => Self::NoVersion,
        }
    }

    /// Starts reading the pair on a thread of its own. The window is asked
    /// to paint once it has ended. Where the machine will not start the
    /// thread, the pair is unread.
    fn read(
        history: &History,
        pair: Pair<VersionId>,
        carried: Carried,
        context: egui::Context,
    ) -> Self {
        let order = history.order(pair.clone(), carried.clone());
        let inspect = Arc::clone(&history.inspect);
        let started = Reading::start(context, move |progress: &Progress| {
            read_pair(order, &inspect, progress)
        });
        match started {
            Ok(job) => Self::Reading(Box::new(PairReading { pair, job })),
            Err(error) => Self::Unread(Box::new(Unread {
                pair,
                reason: format!("cannot start a thread to read the pair on: {error}"),
                carried,
            })),
        }
    }

    /// Puts the pair the reader named against each other in place of the
    /// pair in front of them, going on with what that comparison built up.
    /// The picture gives way to the loader at once.
    pub(crate) fn pick(
        &mut self,
        history: &History,
        pair: Pair<VersionId>,
        context: egui::Context,
    ) -> Result<(), PickersWait> {
        let carried = match std::mem::replace(self, Self::NoVersion) {
            Self::Standing(session) => session.carried(),
            Self::Unread(unread) => unread.carried,
            waiting @ (Self::NoVersion | Self::Reading(_)) => {
                *self = waiting;
                return Err(PickersWait);
            }
        };
        *self = Self::read(history, pair, carried, context);
        Ok(())
    }

    /// Takes up the reading of a pair once it has ended: the versions it
    /// read enter the history, and the comparison stands or says why it
    /// cannot. A reading still running stands. A panic of the reading is
    /// raised here.
    pub(crate) fn take_read(&mut self, history: &mut History) {
        *self = match std::mem::replace(self, Self::NoVersion) {
            Self::Reading(reading) => {
                let PairReading { pair, job } = *reading;
                match job.end() {
                    Err(job) => Self::Reading(Box::new(PairReading { pair, job })),
                    Ok(read) => {
                        history.readings.extend(read.fresh);
                        match read.outcome {
                            Ok(session) => Self::Standing(Box::new(session)),
                            Err(unread) => Self::Unread(unread),
                        }
                    }
                }
            }
            other => other,
        };
    }

    /// The pair the pickers name; None while the history lists no version.
    pub(crate) fn pair(&self) -> Option<&Pair<VersionId>> {
        match self {
            Self::NoVersion => None,
            Self::Reading(reading) => Some(&reading.pair),
            Self::Standing(session) => Some(&session.pair),
            Self::Unread(unread) => Some(&unread.pair),
        }
    }

    /// Whether the reader can name another pair.
    pub(crate) fn pickers_answer(&self) -> bool {
        matches!(self, Self::Standing(_) | Self::Unread(_))
    }

    /// What the reading of the pair has got to; None while no pair is read.
    pub(crate) fn progress(&self) -> Option<&Progress> {
        match self {
            Self::Reading(reading) => Some(reading.job.progress()),
            Self::NoVersion | Self::Standing(_) | Self::Unread(_) => None,
        }
    }

    pub(crate) fn standing(&self) -> Option<&CompareSession> {
        match self {
            Self::Standing(session) => Some(session),
            Self::NoVersion | Self::Reading(_) | Self::Unread(_) => None,
        }
    }

    pub(crate) fn standing_mut(&mut self) -> Option<&mut CompareSession> {
        match self {
            Self::Standing(session) => Some(session),
            Self::NoVersion | Self::Reading(_) | Self::Unread(_) => None,
        }
    }

    /// Why no comparison stands, where none can for the history or for the
    /// pair named.
    pub(crate) fn failure(&self) -> Option<&str> {
        match self {
            Self::NoVersion => Some("this project lists no version to compare"),
            Self::Unread(unread) => Some(&unread.reason),
            Self::Reading(_) | Self::Standing(_) => None,
        }
    }
}

/// Reads whatever of the pair the history does not hold yet and stands the
/// comparison of it, its first picture included. Runs on a thread of its
/// own; the window only takes up what it hands back.
fn read_pair(order: Order, inspect: &VersionInspector, progress: &Progress) -> PairRead {
    let Order {
        pair,
        mut held,
        labels,
        carried,
    } = order;
    let mut fresh = Vec::new();
    let mut side = |id: &VersionId, label: &str| -> Result<Arc<Inspection>, InspectVersionError> {
        if let Some(reading) = held.get(id) {
            return Ok(Arc::clone(reading));
        }
        progress.names(format!("Reading {label}"));
        let reading = Arc::new(inspect(id, progress)?);
        held.insert(id.clone(), Arc::clone(&reading));
        fresh.push((id.clone(), Arc::clone(&reading)));
        Ok(reading)
    };
    let readings = side(&pair.before, &labels.before).and_then(|before| {
        Ok(Pair {
            before,
            after: side(&pair.after, &labels.after)?,
        })
    });
    let outcome = match readings {
        Ok(readings) => {
            progress.names(format!(
                "Comparing {} with {}",
                short(&pair.before),
                short(&pair.after)
            ));
            progress.arranging();
            Ok(CompareSession::stand(pair, readings, carried))
        }
        // The picture cannot stand without both versions, so where it would
        // have stood the reader meets the whole failure instead - the step
        // that stopped, and every cause under it.
        Err(error) => Err(Box::new(Unread {
            pair,
            reason: whole_reason(&error),
            carried,
        })),
    };
    PairRead { fresh, outcome }
}

/// One comparison in front of the reader: the pair, the architectures
/// behind it, and everything that paints the picture of the difference.
pub(crate) struct CompareSession {
    pair: Pair<VersionId>,
    /// The reading of each side: its architecture, and everywhere the
    /// analyzers could not read what its sources hold.
    readings: Pair<Arc<Inspection>>,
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
    /// What the selection puts in focus on the canvas.
    focus: Derived<Asked, Option<Focus>>,
    /// What the panel says about the selection.
    story: Derived<Asked, Arc<Story>>,
    /// The declarations of the sides read only in part, by scene: the gaps
    /// a side declares change only with the pair and the cut, and both
    /// build a new scene.
    declarations: Derived<u64, Arc<Vec<(String, Declaration)>>>,
}

impl CompareSession {
    /// The comparison of two read versions, its first picture painted, going
    /// on with what the comparison before it built up. The camera has not
    /// stood yet, so the first frame fits the whole picture.
    fn stand(pair: Pair<VersionId>, readings: Pair<Arc<Inspection>>, carried: Carried) -> Self {
        let comparison = Comparison::between(&readings.before.graph, &readings.after.graph);
        let mut cut = carried.cut;
        // The pair was named to see what changed between it, so the
        // boundaries hiding a change open by themselves. The reader closes
        // what they do not care for, and the Focus changes button reopens.
        cut.open.extend(boundaries_hiding_changes(&comparison));
        let mut session = Self {
            status: (pair.before == pair.after).then(|| {
                "Both pickers name one version; the picture shows it against itself.".to_owned()
            }),
            pair,
            readings,
            weights: layout::concept_weights(comparison.union()),
            counts: FileCounts::of(comparison.union()),
            board: Switchboard::of(comparison.union()),
            comparison,
            cut,
            scene: Err("not painted yet".to_owned()),
            generation: 0,
            strokes: canvas::Strokes::default(),
            renames: Renames::default(),
            camera: Camera::default(),
            viewport: Rect::NOTHING,
            selection: carried.selection,
            palette: Palette::default(),
            focus: Derived::default(),
            story: Derived::default(),
            declarations: Derived::default(),
        };
        session.repaint();
        session
    }

    /// What this comparison has built up, for the next pair to go on with.
    fn carried(self) -> Carried {
        Carried {
            cut: self.cut,
            selection: self.selection,
        }
    }

    /// What the panel says about the selection in the scene in front of the
    /// reader.
    fn story(&mut self) -> Arc<Story> {
        Arc::clone(
            self.story
                .of((self.generation, self.selection.clone()), || {
                    Arc::new(Story::of(
                        self.selection.as_ref(),
                        &self.scene,
                        &self.comparison,
                        &self.renames,
                        &self.cut,
                    ))
                }),
        )
    }

    /// The declaration of every side read only in part, the before first.
    fn declarations(&mut self) -> Arc<Vec<(String, Declaration)>> {
        Arc::clone(self.declarations.of(self.generation, || {
            Arc::new(
                partial_reads(&self.pair, &self.readings, &self.cut, &self.board)
                    .into_iter()
                    .filter_map(|(side, gaps)| Some((side, Declaration::of(&gaps)?)))
                    .collect(),
            )
        }))
    }

    /// Whether the search palette holds the keyboard.
    pub(crate) fn searching(&self) -> bool {
        self.palette.is_open()
    }

    /// The sides of the pair the analyzers could not read in full, as the
    /// panel declares them.
    #[cfg(test)]
    fn partial_reads(&self) -> Vec<(String, Vec<DeclaredGap>)> {
        partial_reads(&self.pair, &self.readings, &self.cut, &self.board)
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
                    edges: edge_visuals(&view, comparison),
                    nodes: node_statuses(&view, comparison),
                    world: canvas::world_bounds(&layout),
                    outline: Outline::of(&layout),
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
    pub(crate) fn flip(&mut self, flip: &switches::Flip) {
        switches::flip(&mut self.cut, &self.board, flip);
        self.repaint();
    }

    /// Opens every boundary the picture offers to open.
    pub(crate) fn open_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.expand_frontier(&scene.view) {
            self.repaint();
        }
    }

    /// Closes the innermost open boundaries.
    pub(crate) fn close_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.collapse_frontier(&scene.view) {
            self.repaint();
        }
    }

    /// Opens the boundary, revealing one layer of its contents.
    pub(crate) fn expand(&mut self, id: &ElementId) {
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
    pub(crate) fn focus_changes(&mut self) {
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
    pub(crate) fn expand_fully(&mut self, id: &ElementId) {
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
    pub(crate) fn locate(&mut self, hit: &Hit) {
        let before = self.cut.clone();
        self.cut.reveal(self.comparison.union(), hit);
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

    /// Lets go of whatever stands selected, as a click on the background
    /// does.
    #[cfg(test)]
    pub(crate) fn deselect(&mut self) {
        self.selection = None;
    }

    /// Which of the scenes this comparison built stands in the picture;
    /// None where the cut could not be painted.
    #[cfg(test)]
    pub(crate) fn painted(&self) -> Option<u64> {
        self.scene.as_ref().ok().map(|scene| scene.generation)
    }
}

/// The sides of a pair the analyzers could not read in full, the before
/// first, each with what they could not read.
///
/// A side is named as the reader names it - by the picker it stands under,
/// and by the version that picker holds - because a warning that named the
/// version alone would leave them matching ids against a heading that has
/// scrolled away.
///
/// Where both pickers name one version the two sides are one: the picture
/// shows that version against itself, so calling the reading a before or an
/// after would invent a difference between it and itself.
///
/// Each side declares the gaps of the analyzers not wholly off in the
/// comparison's cut, as a picture declares its own.
fn partial_reads(
    pair: &Pair<VersionId>,
    readings: &Pair<Arc<Inspection>>,
    cut: &Cut,
    board: &Switchboard,
) -> Vec<(String, Vec<DeclaredGap>)> {
    let sides = if pair.before == pair.after {
        vec![("Both sides", &pair.before, &readings.before)]
    } else {
        vec![
            ("Before", &pair.before, &readings.before),
            ("After", &pair.after, &readings.after),
        ]
    };
    sides
        .into_iter()
        .filter_map(|(picker, id, reading)| {
            let gaps = crate::declared(&reading.gaps, cut, board);
            (!gaps.is_empty()).then(|| (format!("{picker} ({})", short(id)), gaps))
        })
        .collect()
}

/// The pair a comparison opens on: the newest version against the one
/// before it. A project with a single version compares it with itself, and
/// the picture then says nothing changed - which is the truth about it.
/// None while the history lists no version at all.
fn default_pair(versions: &[Version]) -> Option<Pair<VersionId>> {
    let after = versions.first()?;
    let before = versions.get(1).unwrap_or(after);
    Some(Pair {
        before: before.id.clone(),
        after: after.id.clone(),
    })
}

/// Every boundary standing above a change: the frames to open so each
/// arrival, each departure, and each element changed inside shows at its
/// own level. A changed dependency counts through both of its endpoints -
/// a connection drawn between two surviving boundaries is as much a change
/// as a boundary of its own.
pub(crate) fn boundaries_hiding_changes(comparison: &Comparison) -> BTreeSet<ElementId> {
    let union = comparison.union();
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
        for frame in union.ancestors_of(id) {
            // A frame already collected brought its own ancestors with it.
            if !above.insert(frame.clone()) {
                break;
            }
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
/// what the pair itself is worth saying. What acts on the picture waits
/// while no picture stands, and the pickers wait while a pair is read.
pub(crate) fn tools(ui: &mut egui::Ui, history: &History, comparing: &mut Comparing) {
    let Some(named) = comparing.pair().cloned() else {
        return;
    };
    ui.separator();
    let mut picked = named.clone();
    ui.add_enabled_ui(comparing.pickers_answer(), |ui| {
        picker(ui, "Before", &history.versions, &mut picked.before);
        picker(ui, "After", &history.versions, &mut picked.after);
    });
    if picked != named {
        comparing
            .pick(history, picked, ui.ctx().clone())
            .expect("a picker that waits names no other version");
    }
    ui.separator();
    let mut session = comparing.standing_mut();
    ui.add_enabled_ui(session.is_some(), |ui| {
        picture_tools(ui, session.as_deref_mut());
    });
    if let Some(status) = session.and_then(|session| session.status.as_ref()) {
        ui.separator();
        ui.colored_label(ui.visuals().warn_fg_color, status);
    }
}

/// The tools that act on the picture of a standing comparison, offered
/// disabled while none stands.
fn picture_tools(ui: &mut egui::Ui, mut session: Option<&mut CompareSession>) {
    if let Some(request) = switches::layer_buttons(ui)
        && let Some(session) = session.as_deref_mut()
    {
        session.obey(request);
    }
    let changes = session
        .as_deref()
        .is_some_and(|session| !session.comparison.delta().is_empty());
    let focus = ui
        .add_enabled(changes, egui::Button::new("Focus changes"))
        .on_hover_text(
            "Open every boundary that hides a change, so each arrival, \
             each departure, and each change inside shows at its own level.",
        );
    let focus = if session.is_some() {
        focus.on_disabled_hover_text("These versions hold no change to focus")
    } else {
        focus
    };
    if focus.clicked()
        && let Some(session) = session.as_deref_mut()
    {
        session.focus_changes();
        session.refit();
    }
    let open = session
        .as_deref()
        .and_then(|session| session.scene.as_ref().ok())
        .map(|scene| scene.view.open.len())
        .unwrap_or_default();
    if let Some(standing) = switches::standing(open) {
        ui.label(egui::RichText::new(standing).weak().small());
    }
    ui.separator();
    if ui.button("Search (Ctrl+F)").clicked()
        && let Some(session) = session.as_deref_mut()
    {
        session.palette.open();
    }
    if ui
        .button("Fit (Home)")
        .on_hover_text(
            "Bring the whole picture back into the canvas. \
             Home, or a double click on the background.",
        )
        .clicked()
        && let Some(session) = session
    {
        session.refit();
    }
}

/// One version picker, naming another version in `chosen` where the reader
/// picks one.
fn picker(ui: &mut egui::Ui, label: &str, versions: &[Version], chosen: &mut VersionId) {
    egui::ComboBox::from_label(label)
        .selected_text(picked_as(versions, chosen))
        .show_ui(ui, |ui| {
            for version in versions {
                ui.selectable_value(chosen, version.id.clone(), entry(version))
                    // The short id names the version everywhere; the whole
                    // one is what a reader pastes into their own tools.
                    .on_hover_text(version.id.as_str());
            }
        })
        .response
        .on_disabled_hover_text("Waits until the versions named are read");
}

/// How the pickers name one version of those listed. A version the list
/// leaves out is named by its short id alone.
fn picked_as(versions: &[Version], id: &VersionId) -> String {
    versions
        .iter()
        .find(|version| version.id == *id)
        .map_or_else(|| short(id), entry)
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

/// The panel beside the comparison: what the comparison says, or why none
/// stands. A pair being read has nothing to say beside its loader, so the
/// panel does not stand meanwhile.
pub(crate) fn panel(ui: &mut egui::Ui, comparing: &mut Comparing) {
    match comparing {
        Comparing::Standing(session) => story_panel(ui, session),
        Comparing::NoVersion | Comparing::Unread(_) => {
            if let Some(reason) = comparing.failure() {
                crate::failure(ui, reason);
            }
        }
        Comparing::Reading(_) => {}
    }
}

/// What changed, about the whole picture or about the one thing the reader
/// selected. It only reads - a comparison states what happened, and nothing
/// here can answer back.
fn story_panel(ui: &mut egui::Ui, session: &mut CompareSession) {
    // A comparison reads every difference between the two sides as something
    // that happened, so a side read only in part invents history: what the
    // analyzers missed in the older version arrives out of nowhere, and what
    // they missed in the newer one leaves. Which side is thin therefore
    // stands above the story, named, before the reader reads a single change
    // out of it.
    let partial = session.declarations();
    for (side, declaration) in partial.iter() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{side}: {}", declaration.warning),
        );
    }
    if !partial.is_empty() {
        // The warning stands still while everything below it scrolls, and a
        // scrolling line meeting a standing one flush reads as a fault in
        // the painting.
        ui.separator();
    }
    let story = session.story();
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading(format!(
            "From {} to {}",
            short(&session.pair.before),
            short(&session.pair.after)
        ));
        match &*story {
            Story::Whole(line) => whole_story(ui, line),
            Story::Boundary {
                name,
                element,
                told,
            } => boundary(ui, name, element.as_ref(), told),
            Story::Connection {
                heading,
                tally,
                rows,
            } => connection(ui, session, heading, tally, rows),
            Story::Gone => {}
        }
        for (side, declaration) in partial.iter() {
            crate::partial_read_files(
                ui,
                &format!("Where the reading of {side} stopped short:"),
                declaration,
            );
        }
    });
}

/// What the comparison's panel says, worked out once per selection and
/// scene. A frame only paints it.
enum Story {
    /// Nothing is selected: what happened between the two versions as a
    /// whole, in one line.
    Whole(String),
    Boundary {
        name: String,
        /// The box as the view draws it, for its marks; None where the view
        /// draws no such box.
        element: Option<Element>,
        told: &'static str,
    },
    Connection {
        heading: String,
        /// How many of the dependencies behind it arrive, leave and stay.
        tally: String,
        rows: Vec<inspector::Row>,
    },
    /// The selection stands in no picture: the union could not be cut into one.
    Gone,
}

impl Story {
    fn of(
        selection: Option<&Selection>,
        scene: &Result<Scene, String>,
        comparison: &Comparison,
        renames: &Renames,
        cut: &Cut,
    ) -> Self {
        let Some(selection) = selection else {
            return Self::Whole(whole_line(comparison));
        };
        let Ok(scene) = scene else {
            return Self::Gone;
        };
        let labels = Labels::renaming(&scene.view.graph, renames);
        match selection {
            Selection::Node(id) => Self::Boundary {
                name: labels.qualified(id),
                element: scene.view.graph.element(id).cloned(),
                told: told(scene.nodes.get(id).copied()),
            },
            Selection::Edge(relation) => Self::Connection {
                heading: format!(
                    "{} {} {}",
                    labels.qualified(&relation.from),
                    glyph::OUTWARD,
                    labels.qualified(&relation.to)
                ),
                tally: tally(comparison, &scene.view, relation),
                rows: dependency_rows(comparison, &scene.view, cut, relation),
            },
        }
    }
}

/// What happened between the two versions, counted in one line.
fn whole_line(comparison: &Comparison) -> String {
    let delta = comparison.delta();
    let dependencies = |relations: &[Relation]| {
        relations
            .iter()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .count()
    };
    format!(
        "{} boundaries arrive, {} leave, {} change inside; {} dependencies arrive, {} leave.",
        delta.added_elements.len(),
        delta.removed_elements.len(),
        delta.changed_elements.len(),
        dependencies(&delta.added_relations),
        dependencies(&delta.removed_relations),
    )
}

fn whole_story(ui: &mut egui::Ui, line: &str) {
    ui.label(line);
    ui.separator();
    ui.label("Green arrives, red leaves, amber stands in both versions and changes inside.");
    ui.label("Select a boundary or a connection to read what happened to it.");
}

fn boundary(ui: &mut egui::Ui, name: &str, element: Option<&Element>, told: &str) {
    ui.label(name);
    if let Some(element) = element {
        inspector::marks(ui, element);
    }
    ui.separator();
    ui.label(told);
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
fn connection(
    ui: &mut egui::Ui,
    session: &mut CompareSession,
    heading: &str,
    tally: &str,
    rows: &[inspector::Row],
) {
    ui.label(heading);
    ui.separator();
    ui.label(tally);
    if let Some(target) = inspector::concrete_dependencies(ui, rows) {
        session.selection = Some(target.clone());
        session.reveal(&target);
    }
}

/// How many of the dependencies behind one drawn connection arrive, leave
/// and stay, in one line.
fn tally(comparison: &Comparison, view: &BoundaryView, relation: &Relation) -> String {
    let presences: Vec<Presence> = view
        .concrete_behind(relation)
        .iter()
        .filter_map(|concrete| comparison.presence_of_relation(concrete))
        .collect();
    let counted = |wanted: Presence| {
        presences
            .iter()
            .filter(|presence| **presence == wanted)
            .count()
    };
    format!(
        "{} dependencies arrive, {} leave, {} stay.",
        counted(Presence::OnlyAfter),
        counted(Presence::OnlyBefore),
        counted(Presence::InBoth),
    )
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

/// What stands where the comparison's picture stands: the picture, the
/// loader while the pair is read, or why no comparison stands.
pub(crate) fn picture(ui: &mut egui::Ui, comparing: &mut Comparing) {
    match comparing {
        Comparing::Standing(session) => canvas(ui, session),
        Comparing::Reading(reading) => loader::show(ui, reading.job.progress()),
        Comparing::NoVersion | Comparing::Unread(_) => {
            if let Some(reason) = comparing.failure() {
                ui.colored_label(ui.visuals().error_fg_color, reason);
            }
        }
    }
}

/// The boundary canvas of a comparison, and what a click on it does.
fn canvas(ui: &mut egui::Ui, session: &mut CompareSession) {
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
            world: scene.world,
            edges: &scene.edges,
            nodes: &scene.nodes,
            renames: &session.renames,
            counts: &session.counts,
            selected_edge,
            selected_node,
            focus: focus_in(&mut session.focus, scene, session.selection.as_ref()),
            outline: &scene.outline,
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

/// The switch panel of the comparison, over its own cut, while a comparison
/// stands.
pub(crate) fn switches(ui: &mut egui::Ui, comparing: &mut Comparing) {
    if let Some(session) = comparing.standing_mut()
        && let Some(flip) = switches::panel(ui, &session.cut, &session.board)
    {
        session.flip(&flip);
    }
}

/// The search and the keys that stand over the comparison, while one
/// stands. Escape is not among them: nothing here waits for a click, and
/// nothing scopes the picture, so there is nothing to step out of.
pub(crate) fn overlay(ctx: &egui::Context, comparing: &mut Comparing) {
    if let Some(session) = comparing.standing_mut() {
        overlay_standing(ctx, session);
    }
}

fn overlay_standing(ctx: &egui::Context, session: &mut CompareSession) {
    let found = palette::show(
        ctx,
        &mut session.palette,
        session.comparison.union(),
        session.generation,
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
    use cutaway_architecture::{ArchitectureGraph, DependencyKind, DependencyOrigin};
    use cutaway_inspection::ports::source_analyzer::GapReason;
    use cutaway_inspection::ports::source_tree::SourcePath;

    use eframe::egui::emath::TSTransform;
    use eframe::egui::vec2;

    use super::*;
    use std::time::Duration;

    use cutaway_inspection::ports::progress::ProgressObserver;

    use crate::fixture::{
        BROKEN, analyzer, counted_versions, graph_of as wired, held_versions, id, listed,
        version_reading,
    };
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
        default_pair(&versions).map(|pair| (pair.before.to_string(), pair.after.to_string()))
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
            Box::new(move |id: &VersionId, _: &dyn ProgressObserver| {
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

    /// The comparison of the history's default pair, read on this thread.
    fn standing(history: &History) -> CompareSession {
        let pair = default_pair(&history.versions).expect("the history lists a version");
        read_pair(
            history.order(pair, Carried::default()),
            &history.inspect,
            &Progress::new(),
        )
        .outcome
        .unwrap_or_else(|unread| panic!("the pair reads: {}", unread.reason))
    }

    fn named(before: &str, after: &str) -> Pair<VersionId> {
        Pair {
            before: VersionId::new(before).unwrap(),
            after: VersionId::new(after).unwrap(),
        }
    }

    /// The versions a comparison picks from, newest first: three that read
    /// as [`version_reading`] has them, and one that cannot be read.
    const VERSIONS: [&str; 4] = ["v3", "v2", "v1", BROKEN];

    /// Takes up the reading in flight once it has ended.
    fn settle(comparing: &mut Comparing, history: &mut History) {
        while comparing.progress().is_some() {
            std::thread::sleep(Duration::from_millis(1));
            comparing.take_read(history);
        }
    }

    #[test]
    fn showing_compare_starts_reading_the_newest_pair_while_the_pickers_wait() {
        let (inspect, gate) = held_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);

        let mut comparing = Comparing::asked(&history, egui::Context::default());

        assert_eq!(gate.asked().as_str(), "v2", "the before side is read first");
        assert_eq!(comparing.pair(), Some(&named("v2", "v3")));
        assert!(comparing.progress().is_some(), "the loader stands");
        assert!(
            comparing.standing().is_none(),
            "no picture stands while the pair is read"
        );
        assert!(!comparing.pickers_answer());
        assert_eq!(
            comparing.pick(&history, named("v1", "v3"), egui::Context::default()),
            Err(PickersWait)
        );
        assert_eq!(
            comparing.pair(),
            Some(&named("v2", "v3")),
            "the pair being read stands"
        );
        gate.release();
        gate.answer();
        settle(&mut comparing, &mut history);
    }

    #[test]
    fn the_loader_names_the_version_it_reads_as_its_picker_names_it() {
        let (inspect, gate) = held_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);
        let mut comparing = Comparing::asked(&history, egui::Context::default());

        gate.asked();

        assert_eq!(
            comparing.progress().and_then(Progress::subject).as_deref(),
            Some("Reading v2  what v2 did")
        );
        gate.release();
        gate.answer();
        settle(&mut comparing, &mut history);
    }

    #[test]
    fn a_finished_read_stands_the_comparison_of_the_pair_and_the_pickers_answer() {
        let (inspect, _) = counted_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);
        let mut comparing = Comparing::asked(&history, egui::Context::default());

        settle(&mut comparing, &mut history);

        let session = comparing.standing().expect("the comparison stands");
        assert_eq!(session.pair, named("v2", "v3"));
        assert!(session.scene.is_ok(), "its picture is painted");
        assert!(comparing.pickers_answer());
    }

    #[test]
    fn a_version_read_once_is_not_read_again_for_a_later_pair() {
        let (inspect, calls) = counted_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);
        let context = egui::Context::default();
        let mut comparing = Comparing::asked(&history, context.clone());
        settle(&mut comparing, &mut history);

        comparing
            .pick(&history, named("v1", "v2"), context)
            .expect("the pickers answer");
        settle(&mut comparing, &mut history);

        assert!(comparing.standing().is_some(), "the later pair stands");
        assert_eq!(
            [calls.of("v1"), calls.of("v2"), calls.of("v3")],
            [1, 1, 1],
            "every version is read once"
        );
    }

    #[test]
    fn a_failed_read_shows_its_reason_and_the_pickers_answer_with_the_pair_kept() {
        let (inspect, _) = counted_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);
        let context = egui::Context::default();
        let mut comparing = Comparing::asked(&history, context.clone());
        settle(&mut comparing, &mut history);

        comparing
            .pick(&history, named(BROKEN, "v3"), context.clone())
            .expect("the pickers answer");
        settle(&mut comparing, &mut history);

        assert!(comparing.standing().is_none(), "no picture stands");
        assert_eq!(
            comparing.failure(),
            Some("cannot read the repository at that version: the commit cannot be read")
        );
        assert!(comparing.pickers_answer());
        assert_eq!(comparing.pair(), Some(&named(BROKEN, "v3")));
        comparing
            .pick(&history, named("v1", "v3"), context)
            .expect("the pickers answer another pair");
        settle(&mut comparing, &mut history);
        assert!(comparing.standing().is_some(), "the other pair stands");
    }

    #[test]
    fn a_picked_pair_keeps_the_boundaries_the_pair_before_it_opened() {
        let (inspect, _) = counted_versions(version_reading);
        let mut history = History::new(listed(&VERSIONS), inspect);
        let context = egui::Context::default();
        let mut comparing = Comparing::asked(&history, context.clone());
        settle(&mut comparing, &mut history);
        let session = comparing.standing_mut().expect("the comparison stands");
        session.expand(&id("a"));
        let opened = session.cut.open.clone();
        assert!(opened.contains(&id("a")), "the reader opened a box");

        comparing
            .pick(&history, named("v1", "v3"), context)
            .expect("the pickers answer");
        settle(&mut comparing, &mut history);

        let open = &comparing
            .standing()
            .expect("the later pair stands")
            .cut
            .open;
        assert!(
            open.is_superset(&opened),
            "every box open before stays open: {opened:?} against {open:?}"
        );
    }

    /// The sides a comparison declares as read only in part, in the order it
    /// declares them.
    fn declared(history: &History) -> Vec<String> {
        standing(history)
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
        let mut session = standing(&history(&["newer", "older"], &["older"]));
        session.flip(&switches::Flip::Analyzer(analyzer()));
        assert!(
            session.partial_reads().is_empty(),
            "with nothing of the analyzer in the picture, nothing of it is missing"
        );
    }

    #[test]
    fn the_declared_sides_follow_a_flip_of_the_switches() {
        let mut session = standing(&history(&["newer", "older"], &["older"]));
        assert_eq!(session.declarations().len(), 1);

        session.flip(&switches::Flip::Analyzer(analyzer()));

        assert!(session.declarations().is_empty());
    }

    #[test]
    fn the_story_follows_the_selection() {
        let mut session = standing(&history(&["newer", "older"], &[]));
        assert!(matches!(*session.story(), Story::Whole(_)));

        session.selection = Some(Selection::Node(ElementId::root()));

        assert!(matches!(*session.story(), Story::Boundary { .. }));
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
            Box::new(|_: &VersionId, _: &dyn ProgressObserver| {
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
        let mut session = standing(&history);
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
            Box::new(|version: &VersionId, _: &dyn ProgressObserver| {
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
        let session = standing(&history);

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
