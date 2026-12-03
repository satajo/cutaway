//! GUI adapter: the eframe/egui desktop shell of Cutaway.
//!
//! The window works in two modes, and the rail on the left says which.
//! Explore is everything below: the architecture as the sources have it,
//! read through a lens and marked up with a plan. Compare puts two versions
//! of the project against each other and paints what happened between them
//! in the same visual language - green for what arrives, red for what goes,
//! amber for a boundary that stands and changes inside. The plan stays out
//! of Compare: a comparison states what happened, not what should.
//!
//! The GUI drives the application core and knows nothing about where
//! architectures or plans come from: the composition root hands it a
//! [`ProjectOpener`] and every opened project carries its own
//! [`PlanStore`]. The boundary canvas shows the directory tree of the
//! repository as nested boxes - one open root box named after the
//! repository's directory, a box for every directory and file under it, and
//! the declarations analyzers read inside the files - cut along a frontier
//! of open boundaries. The user severs, draws, and annotates connections,
//! marks whole boundaries for removal, and plans new ones, and every markup
//! lands in the project's plan immediately.
//!
//! What the plan adds stands in the picture beside what the sources declare:
//! the lens views the architecture with the plan's own additions drawn in,
//! so a planned directory, file, type or function takes a box, receives
//! connections, and rolls up exactly as a real one does. What the plan
//! removes stays in the picture too, marked red: the reader must see what is
//! going. What the plan modifies - renamed, split, merged, reworked - stays
//! where it is and turns amber: a modification states intent for whoever
//! implements the plan and redraws nothing, so only the mark can say it.
//!
//! The switch panel under the toolbar sets which results of which analyzer
//! the picture shows - marks, declared dependencies, imports, types,
//! functions, inline modules - and the frontier says how deep it reaches: a
//! double click on a boundary, or the inspector's Expand and Collapse,
//! opens or closes one layer of that boundary, and the layer buttons step
//! the whole frontier at once. Every such change carries the selection
//! across, because the subject of the question stays the reader's.
//!
//! Focusing scopes the picture to one boundary: it becomes the whole
//! picture, its dependency partners stand at the border as single closed
//! boxes, and the rest of the project leaves. The scope outlives the
//! switches and every expansion - those say how the boundary is read, not
//! which boundary is read - and the toolbar names it until the reader shows
//! everything again.

mod bundle;
mod camera;
mod canvas;
mod compare;
mod continuity;
#[cfg(test)]
mod fixture;
mod focus;
mod glyph;
mod inspector;
mod label;
mod layout;
mod minimap;
mod palette;
mod routing;
mod summary;
mod switches;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use cutaway_architecture::{ArchitectureGraph, ElementId, ElementName, Relation, RelationKind};
use cutaway_inspection::ports::project_history::{Version, VersionId};
use cutaway_inspection::ports::source_tree::SourcePath;
use cutaway_inspection::{DeclaredGap, Inspection, InspectionError};
use cutaway_lenses::{BoundaryView, Cut, Hit, Switchboard, boundary_view};
use cutaway_planning::ports::plan_store::PlanStore;
use cutaway_planning::{
    GroupStanding, Modification, ModificationKind, Note, Plan, PlanError, PlannedKind,
    ProposedChange, SplitParts, Subject, addition_of_element,
};
use eframe::egui::{self, Rect};

use crate::camera::Camera;
use crate::canvas::{CanvasAction, Content, EdgeStatus, EdgeVisual, NodeStatus};
use crate::continuity::Piece;
use crate::focus::Containment;
use crate::label::{Labels, Renames};
use crate::layout::{FileCounts, Layout};
use crate::palette::Palette;

/// Everything the GUI needs about one opened project. The composition root
/// builds this from the real adapters.
pub struct OpenedProject {
    pub graph: ArchitectureGraph,
    /// Everywhere the analyzers could not read what the sources hold. A
    /// picture standing on a partial read travels with the declaration of
    /// what is missing from it.
    pub gaps: Vec<DeclaredGap>,
    pub plan: Plan,
    pub store: Box<dyn PlanStore>,
    /// The project's recent versions, newest first. The comparison picks its
    /// pair from these.
    pub versions: Vec<Version>,
    pub inspect_version: VersionInspector,
}

/// Opens the project at a path. Failures arrive typed and whole: the variant
/// names the step that failed and carries the failure behind it, so the GUI
/// renders the entire cause chain down to the file that could not be read. It
/// still never reacts to individual causes - the variants say where the
/// opening stopped, never what to do about it.
pub type ProjectOpener = Box<dyn Fn(&Path) -> Result<OpenedProject, OpenProjectError>>;

/// Why a project could not be opened, named by the step that failed. What
/// stands behind the repository and the plan is whatever adapter serves them,
/// so those failures cross as opaque sources: the GUI knows the steps of an
/// opening, never the technologies carrying them out. What the inspection
/// core says crosses as itself - the GUI drives that core and speaks its
/// language.
#[derive(Debug, thiserror::Error)]
pub enum OpenProjectError {
    /// Opening the repository, or reading the versions it lists: one
    /// repository answers for both, and the reader who picked the folder is
    /// told the folder failed them either way.
    #[error("cannot read the repository")]
    Repository {
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("cannot read the architecture")]
    Inspection {
        #[from]
        source: InspectionError,
    },
    #[error("cannot load the plan")]
    Plan {
        source: Box<dyn Error + Send + Sync>,
    },
}

/// Reads the architecture of one version of the opened project. What a
/// version is stays with the adapter that listed it; the GUI only ever
/// hands back an id it was given.
pub type VersionInspector = Box<dyn Fn(&VersionId) -> Result<Inspection, InspectVersionError>>;

/// Why one version of the project could not be read. No plan is read when a
/// version is pinned - a comparison states what happened, not what should -
/// so the steps end at the architecture.
#[derive(Debug, thiserror::Error)]
pub enum InspectVersionError {
    #[error("cannot read the repository at that version")]
    Repository {
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("cannot read the architecture")]
    Inspection {
        #[from]
        source: InspectionError,
    },
}

/// The whole of what an error says, from the headline down to the last cause:
/// every link of the chain, joined with ": ". A headline alone names the step
/// that failed and never the file or the reason behind it, and that is
/// precisely what the reader needs to act.
///
/// A link that merely passes its source's words along - `#[error(transparent)]`
/// and its kin - says nothing of its own, so it is left out rather than
/// printed twice.
fn whole_reason(error: &dyn Error) -> String {
    let mut chain: Vec<String> = Vec::new();
    let mut link = Some(error);
    while let Some(current) = link {
        let said = current.to_string();
        if chain.last() != Some(&said) {
            chain.push(said);
        }
        link = current.source();
    }
    chain.join(": ")
}

/// How a picture built on a partial read declares itself: how many files the
/// analyzers could not read to the end, what that leaves out of what stands
/// in front of the reader, and where the files themselves are named.
///
/// It counts files and not gaps, because one file can stop a reading twice
/// over - two analyzers reading one file, or one reading stopping at two
/// places in it - and the reader counts what they would have to go
/// and open. Taking the gaps themselves rather than a number is what keeps
/// the two counts from ever parting.
///
/// A gap is a declared limit and not a failure - the reading went on around
/// it - so this speaks in the voice of a warning and never of an error. It
/// says what is at stake rather than that something went wrong, because the
/// risk here is a thin picture read as a whole one.
fn partial_read(gaps: &[DeclaredGap]) -> String {
    let files: BTreeSet<&SourcePath> = gaps.iter().map(|gap| &gap.path).collect();
    if files.len() == 1 {
        "1 file could not be read in full; the picture may be missing what it holds. \
         It is named at the end of this panel."
            .to_owned()
    } else {
        format!(
            "{} files could not be read in full; the picture may be missing what they hold. \
             They are named at the end of this panel.",
            files.len()
        )
    }
}

/// Every file the reading stopped short in, and where it stopped, under a
/// heading of the caller's own - one panel names the project it is looking
/// at, another the side of a comparison the reading belongs to.
///
/// By path, because a reader arrives here hunting one of them and the order
/// the analyzers ran in is no order at all to a reader. Past the panel's row
/// cap the rest are counted rather than named: the cap is a display limit
/// and not a data limit, and the count above the panel already speaks for
/// all of them.
fn partial_read_files(ui: &mut egui::Ui, heading: &str, gaps: &[DeclaredGap]) {
    ui.separator();
    ui.colored_label(ui.visuals().warn_fg_color, heading);
    let mut sorted: Vec<&DeclaredGap> = gaps.iter().collect();
    sorted.sort_by(|one, other| one.path.cmp(&other.path));
    for gap in sorted.iter().take(inspector::ROW_LIMIT) {
        ui.small(gap.to_string());
    }
    let held_back = sorted.len().saturating_sub(inspector::ROW_LIMIT);
    if held_back > 0 {
        ui.small(format!("{} and {held_back} more", glyph::ELLIPSIS));
    }
}

/// The gaps a picture declares: those of every analyzer not wholly off in
/// its cut. With an analyzer off the picture is as if it had not run, and
/// with nothing of its reading in the picture, nothing of it is missing.
fn declared(gaps: &[DeclaredGap], cut: &Cut, board: &Switchboard) -> Vec<DeclaredGap> {
    gaps.iter()
        .filter(|gap| !cut.analyzer_is_off(board, &gap.analyzer))
        .cloned()
        .collect()
}

/// A failure where the panel's content would have stood. A whole cause chain
/// runs longer than a narrow panel is tall, and a reason the reader cannot
/// read to the end is no reason at all, so it scrolls instead of clipping.
fn failure(ui: &mut egui::Ui, reason: &str) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.colored_label(ui.visuals().error_fg_color, reason);
    });
}

pub fn run(opener: ProjectOpener) -> Result<(), StartupError> {
    eframe::run_native(
        "Cutaway",
        eframe::NativeOptions::default(),
        Box::new(move |_context| Ok(Box::new(CutawayApp::new(opener)))),
    )
    .map_err(|source| StartupError::Gui {
        reason: source.to_string(),
    })
}

#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error("cannot start the GUI: {reason}")]
    Gui { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selection {
    Node(ElementId),
    Edge(Relation),
}

/// What a selection asks the camera to show, in world coordinates: the box
/// of a boundary, and both ends of a connection together, because a
/// connection is the run between them and one end alone says nothing about
/// where the other lies. An end the picture has no box for is left out;
/// nothing the picture draws at all answers None.
fn subject_of(layout: &Layout, selection: &Selection) -> Option<Rect> {
    let boxed = |id| layout.rects.get(id).copied();
    match selection {
        Selection::Node(id) => boxed(id),
        Selection::Edge(relation) => match (boxed(&relation.from), boxed(&relation.to)) {
            (Some(from), Some(to)) => Some(from.union(to)),
            (Some(one), None) | (None, Some(one)) => Some(one),
            (None, None) => None,
        },
    }
}

/// What the toolbar says when a connection carried into a new picture only
/// in part: the new picture draws the dependencies behind it as several
/// connections, and the selection follows the largest of them. Naming the
/// connection the reader asked about tells them which question the picture
/// is still answering.
fn following_a_piece(from: &str, to: &str, piece: &Piece) -> String {
    format!(
        "Following {from} {} {to}: largest piece in this picture, {} of {} dependencies.",
        glyph::OUTWARD,
        piece.carried,
        piece.whole
    )
}

/// A boundary view with everything that paints it. All of it follows from
/// the view, the plan and the concept weights alone - never from where the
/// reader points or what stands selected - so all of it is computed once per
/// rebuild instead of once per frame.
struct Scene {
    view: BoundaryView,
    layout: Layout,
    /// Which rebuild produced this scene. The canvas keeps routed strokes
    /// between frames and reroutes when the number rises, so the count is
    /// what tells one scene from the next without comparing whole graphs.
    generation: u64,
    /// The containment of the view graph, which every walk over the picture
    /// reads: the focus of a selection, the summary, and the labels.
    containment: Containment,
    edges: Vec<EdgeVisual>,
    nodes: BTreeMap<ElementId, NodeStatus>,
    /// The rectangle the whole picture occupies in world coordinates.
    world: Rect,
}

struct Session {
    graph: ArchitectureGraph,
    /// Everywhere the analyzers could not read what the sources hold. The
    /// picture is drawn from what they did read, so the gaps travel with it
    /// and the panel declares them for as long as the session stands.
    gaps: Vec<DeclaredGap>,
    /// The switches the architecture offers. What a plan adds belongs to no
    /// analyzer and offers none, so the sources answer for the whole picture.
    board: Switchboard,
    /// The architecture the picture shows: the sources' graph with the
    /// plan's own additions drawn into it. The lens reads this, and so does
    /// every question about where a planned element sits.
    viewed: ArchitectureGraph,
    plan: Plan,
    store: Box<dyn PlanStore>,
    /// Where the picture cuts the tree: the frontier of open boundaries,
    /// the switches that are off, and the boundary the picture is about.
    cut: Cut,
    /// The new names the plan gives elements. Both the arrangement and the
    /// paint read the labels, so the renames resolve once per rebuild.
    renames: Renames,
    scene: Result<Scene, String>,
    /// How many scenes this session has built. Every rebuild raises it, and
    /// the number rides along in the scene it produced.
    generation: u64,
    /// The strokes the canvas last routed, kept across frames. Nothing about
    /// them follows the pointer or the selection, so they stand until the
    /// scene or the magnification asks for new ones.
    strokes: canvas::Strokes,
    /// Contained-concept counts from the full graph; they size the boxes.
    weights: BTreeMap<ElementId, usize>,
    /// The files beneath every element of the viewed architecture, the
    /// plan's planned files included; a closed directory writes its count.
    counts: FileCounts,
    /// Where the picture stands in front of the reader, and where it is
    /// travelling.
    camera: Camera,
    /// The screen rectangle the canvas painted into last. The canvas knows
    /// the viewport and the inspector does not, yet a selection made in the
    /// inspector must land inside it; the canvas therefore records the
    /// rectangle here every frame. The inspector paints before the canvas,
    /// so it reveals with the rectangle of the previous frame - the same
    /// one, unless the window resized in between.
    viewport: Rect,
    selection: Option<Selection>,
    note_draft: String,
    /// The element the reader is composing in the inspector's add field.
    addition: Addition,
    /// Which modification the reader is composing in the inspector, and the
    /// text it takes. The field outlives one frame, so a reader who asks for
    /// a split keeps typing into a split.
    modifying: Modifying,
    modification_draft: String,
    /// The element waiting for the box it folds into: a merge names a second
    /// element, and the reader picks it on the canvas.
    merging: Option<ElementId>,
    drawing: bool,
    draw_source: Option<ElementId>,
    status: Option<String>,
    /// Searching the whole architecture by name, whatever the picture shows.
    palette: Palette,
}

/// What the reader is composing in the inspector's add field: the name, and
/// the kind of boundary it will be. The kind outlives one frame, so a reader
/// who picks "type" and types a name still adds a type.
#[derive(Debug, Clone)]
struct Addition {
    name: String,
    kind: PlannedKind,
    /// Why the plan refused the last addition the reader asked for, while
    /// that answer stands.
    refused: Option<String>,
}

impl Default for Addition {
    fn default() -> Self {
        Self {
            name: String::new(),
            // A file is what a directory most often gains; a panel whose
            // boundary cannot hold one offers its own kinds and picks the
            // first.
            kind: PlannedKind::File,
            refused: None,
        }
    }
}

/// Which modification the inspector is taking text for. A rename and a split
/// need a name and a list of names; a rework and a merge need neither, so
/// they act the moment the reader asks for them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Modifying {
    #[default]
    Nothing,
    Rename,
    Split,
}

impl Session {
    fn open(
        graph: ArchitectureGraph,
        gaps: Vec<DeclaredGap>,
        plan: &Plan,
        store: Box<dyn PlanStore>,
    ) -> Self {
        let weights = layout::concept_weights(&graph);
        // A stored plan may predate the concrete-relation contract:
        // normalization re-anchors it to this graph before anything reads
        // or extends it, so every markup matches by provenance from here on.
        let plan = plan.normalized(&graph);
        let mut session = Self {
            board: Switchboard::of(&graph),
            viewed: graph.clone(),
            graph,
            gaps,
            plan,
            store,
            cut: Cut::whole(),
            renames: Renames::default(),
            scene: Err("not built yet".to_owned()),
            generation: 0,
            strokes: canvas::Strokes::default(),
            weights,
            counts: FileCounts::default(),
            camera: Camera::default(),
            viewport: Rect::NOTHING,
            selection: None,
            note_draft: String::new(),
            addition: Addition::default(),
            modifying: Modifying::default(),
            modification_draft: String::new(),
            merging: None,
            drawing: false,
            draw_source: None,
            status: None,
            palette: Palette::default(),
        };
        session.rebuild_view();
        session
    }

    /// Paints the cut anew, leaving the camera where it is. Whatever the new
    /// cut no longer shows is dropped.
    ///
    /// The lens views the architecture with the plan's own additions drawn
    /// in - planned elements, their containment, and drawn dependencies - so
    /// what the plan adds rolls up and reattaches at every cut exactly as
    /// the concrete architecture does. Augmenting the graph before lensing,
    /// rather than mapping planned parts through the view here, keeps the
    /// lens pure and this shell thin.
    fn rebuild_view(&mut self) {
        self.viewed = self.plan.viewed_architecture(&self.graph);
        self.counts = FileCounts::of(&self.viewed);
        // A renamed box says what it becomes, so the arrangement must give
        // it room for the longer text: the renames resolve before the
        // layout that measures them.
        self.renames = Renames::of(&self.plan);
        self.generation += 1;
        let generation = self.generation;
        let plan = &self.plan;
        let viewed = &self.viewed;
        let weights = &self.weights;
        let counts = &self.counts;
        let renames = &self.renames;
        self.scene = boundary_view(&self.viewed, &self.cut)
            .map_err(|error| error.to_string())
            .map(|view| {
                let layout = layout::compute(&view.graph, weights, counts, renames);
                Scene {
                    generation,
                    containment: Containment::of(&view.graph),
                    edges: edge_visuals(&view, plan),
                    nodes: node_statuses(&view.graph, viewed, plan),
                    world: canvas::world_bounds(&layout),
                    view,
                    layout,
                }
            });
        if let Some(source) = &self.draw_source
            && !self.shows(source)
        {
            self.draw_source = None;
        }
        if let Some(subject) = &self.merging
            && !self.shows(subject)
        {
            self.merging = None;
        }
        let dropped = self
            .selection
            .as_ref()
            .is_some_and(|selection| !self.shows_selection(selection));
        if dropped {
            self.select(None);
        }
    }

    /// Repaints the picture after a change of the switches or of the whole
    /// frontier, carrying the selection across.
    ///
    /// Element ids hold across cuts, so whatever stood selected reappears as
    /// another box or another connection, and the camera travels to where it
    /// reappeared. When no selection carries across, nothing is selected
    /// and the camera fits the whole new picture.
    ///
    /// A connection can reappear as several, and then the selection follows
    /// the largest piece alone; the toolbar says so, because the reader
    /// asked about the whole.
    fn recut(&mut self) {
        // A new cut is a new question, and the answers to the last one no
        // longer stand.
        self.status = None;
        let before = self
            .selection
            .take()
            .and_then(|selection| Some((self.scene.as_ref().ok()?.view.clone(), selection)));
        self.rebuild_view();
        let carried = before.and_then(|(before, selection)| {
            let after = self.scene.as_ref().ok()?;
            let carried = continuity::translated(&self.graph, &before, &after.view, &selection)?;
            let note = carried.piece.as_ref().and_then(|piece| {
                let Selection::Edge(relation) = &selection else {
                    return None;
                };
                let labels = Labels::of(&before.graph);
                Some(following_a_piece(
                    &labels.qualified(&relation.from),
                    &labels.qualified(&relation.to),
                    piece,
                ))
            });
            Some((carried.selection, note))
        });
        if let Some((selection, note)) = carried {
            self.status = note;
            self.select(Some(selection.clone()));
            self.reveal(&selection);
        } else {
            // A cut that changes many boxes at once names no box to hold,
            // and the old camera coordinates point at arbitrary new content:
            // without a subject to follow, only a fresh fit shows something
            // meaningful.
            self.select(None);
            self.camera.forget();
        }
    }

    /// Flips the switches one act names.
    fn flip(&mut self, flip: &switches::Flip) {
        switches::flip(&mut self.cut, &self.board, flip);
        self.recut();
    }

    /// The gaps the picture declares under its cut.
    fn declared_gaps(&self) -> Vec<DeclaredGap> {
        declared(&self.gaps, &self.cut, &self.board)
    }

    /// Opens every boundary the picture offers to open: the whole frontier
    /// steps one layer deeper.
    fn open_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.expand_frontier(&scene.view) {
            self.recut();
        }
    }

    /// Closes the innermost open boundaries: the frontier steps one layer
    /// back.
    fn close_layer(&mut self) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.collapse_frontier(&scene.view) {
            self.recut();
        }
    }

    /// Opens the boundary, revealing one layer of its contents.
    fn expand(&mut self, id: &ElementId) {
        self.step(id, Cut::expand);
    }

    /// Closes the boundary back into a single box.
    fn collapse(&mut self, id: &ElementId) {
        self.step(id, Cut::collapse);
    }

    /// Opens the boundary and every boundary beneath it, down to the deepest
    /// frame. The walk reaches past what the picture draws, so it reads the
    /// architecture the lens cuts rather than the view cut from it.
    fn expand_fully(&mut self, id: &ElementId) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if self.cut.expand_fully(&scene.view, &self.viewed, id) {
            self.rebuild_holding(id);
        }
    }

    fn step(&mut self, id: &ElementId, step: fn(&mut Cut, &BoundaryView, &ElementId) -> bool) {
        let Ok(scene) = &self.scene else {
            return;
        };
        if step(&mut self.cut, &scene.view, id) {
            self.rebuild_holding(id);
        }
    }

    /// Paints the cut anew with one box held where it stood on the screen,
    /// the rest of the picture taking its new place around it at once.
    fn rebuild_holding(&mut self, id: &ElementId) {
        let before = self.box_of(id);
        self.rebuild_view();
        if let (Some(before), Some(after)) = (before, self.box_of(id)) {
            self.camera.keep_in_place(before, after);
        }
    }

    /// Where the picture draws one box, in world coordinates.
    fn box_of(&self, id: &ElementId) -> Option<Rect> {
        self.scene.as_ref().ok()?.layout.rects.get(id).copied()
    }

    /// Scopes the picture to one boundary: it becomes the whole picture, its
    /// dependency partners stand at the border as single closed boxes, and
    /// everything else leaves.
    fn focus(&mut self, id: &ElementId) {
        self.scoped_to(Some(id.clone()));
    }

    /// Puts the whole project back in the picture.
    fn unfocus(&mut self) {
        self.scoped_to(None);
    }

    /// Moves the picture to another scope. The selection carries over where
    /// the new picture still holds it, and the camera fits the new picture
    /// whole: another scope lays the world out anew, so the old coordinates
    /// point at arbitrary content.
    fn scoped_to(&mut self, scope: Option<ElementId>) {
        if self.cut.scope == scope {
            return;
        }
        self.status = None;
        self.cut.focus(scope);
        self.rebuild_view();
        self.refit();
    }

    /// The whole name of one element as a text beside the picture writes
    /// it, rename included: the name its box draws with where the picture
    /// draws one - a folded box reads its whole chain - and the name the
    /// architecture gives it otherwise.
    fn qualified(&self, id: &ElementId) -> String {
        let graph = match &self.scene {
            Ok(scene) if scene.view.graph.element(id).is_some() => &scene.view.graph,
            _ => &self.viewed,
        };
        Labels::renaming(graph, &self.renames).qualified(id)
    }

    fn shows(&self, id: &ElementId) -> bool {
        self.scene
            .as_ref()
            .is_ok_and(|scene| scene.view.graph.element(id).is_some())
    }

    fn shows_selection(&self, selection: &Selection) -> bool {
        match selection {
            Selection::Node(id) => self.shows(id),
            // A connection reads only where both of its ends do, planned
            // ones included.
            Selection::Edge(relation) => self.shows(&relation.from) && self.shows(&relation.to),
        }
    }

    /// Every concrete dependency behind one rendered connection; empty
    /// while the picture draws no such connection.
    fn concrete_behind(&self, relation: &Relation) -> BTreeSet<Relation> {
        self.scene
            .as_ref()
            .map(|scene| scene.view.concrete_behind(relation))
            .unwrap_or_default()
    }

    /// How the plan stands toward a rendered connection, derived from the
    /// concrete dependencies behind it rather than from the connection's
    /// own name: the name changes with every cut, the dependencies do not.
    fn status_of(&self, relation: &Relation) -> EdgeStatus {
        status_of_group(&self.plan, &self.concrete_behind(relation))
    }

    /// The note the editor shows for a selection. An element the plan
    /// modifies answers with the modification's own note: a rework is
    /// described by its note and nothing else, so the one note field beside
    /// the element must be that note rather than a second remark about an
    /// element the plan is already changing.
    fn current_note_text(&self, selection: &Selection) -> String {
        let note = match selection {
            Selection::Node(id) => match self.plan.modification_of(id) {
                Some(modification) => modification.note.as_ref(),
                None => self.plan.annotation_of(&Subject::Element(id.clone())),
            },
            Selection::Edge(relation) => {
                let concrete = self.concrete_behind(relation);
                note_behind(
                    &self.plan,
                    status_of_group(&self.plan, &concrete),
                    &concrete,
                )
            }
        };
        note.map(|note| note.as_str().to_owned())
            .unwrap_or_default()
    }

    fn select(&mut self, selection: Option<Selection>) {
        self.note_draft = selection
            .as_ref()
            .map(|s| self.current_note_text(s))
            .unwrap_or_default();
        // A half-written modification belongs to the element it was started
        // on; the next subject is a new question.
        self.modifying = Modifying::Nothing;
        self.modification_draft.clear();
        self.addition.refused = None;
        self.selection = selection;
    }

    /// Travels until the whole subject of a selection stands in front of the
    /// reader: a selection made beside the picture, or carried into a
    /// picture cut another way, must be findable in it. A subject
    /// already in comfortable view moves nothing.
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

    /// Puts the whole picture back in front of the reader, exactly as a
    /// double click on the background does: the same fit, travelled to over
    /// the same flight, so the two ways of asking answer alike.
    fn refit(&mut self) {
        let (Some(_), Ok(scene)) = (self.camera.now(), &self.scene) else {
            // No camera yet means no frame has fitted the picture, and the
            // fit that comes shows everything anyway.
            return;
        };
        let world = scene.world;
        self.camera.fly(camera::fit(world, self.viewport));
    }

    /// Puts one hit of a search in front of the reader.
    ///
    /// A search reaches past the picture, so what it found is often hidden
    /// inside closed boundaries, switched off, or outside the scope. The cut
    /// reveals it as the lens rules - every boundary above it opens, its own
    /// switch and the switch of the mark that answered turn on, and a scope
    /// it lies outside drops - and the box showing it becomes the selection
    /// the camera moves to: the hit itself, or the folded box standing for a
    /// folded-away directory.
    fn locate(&mut self, hit: &Hit) {
        let before = self.cut.clone();
        if let Err(error) = self.cut.reveal(&self.viewed, hit) {
            self.status = Some(error.to_string());
            return;
        }
        if self.cut != before {
            self.status = None;
            self.rebuild_view();
            // Another scope lays the world out anew, so the old coordinates
            // point at arbitrary content.
            if self.cut.scope != before.scope {
                self.refit();
            }
        }
        let Ok(scene) = &self.scene else {
            return;
        };
        let Some(found) = scene.view.box_showing(&self.viewed, hit.id()) else {
            return;
        };
        let selection = Selection::Node(found);
        self.select(Some(selection.clone()));
        self.reveal(&selection);
    }

    /// Closes one edit of the plan: the plan goes to the store, a refusal
    /// reads on the toolbar, and the picture is painted anew.
    ///
    /// Every edit ends here, the refused ones included. What the plan says
    /// is part of what the picture shows - a severed connection, a box on
    /// its way out, a note beside a dependency - and the picture reads that
    /// off the scene it was last given, never off the plan of the moment. An
    /// edit that got halfway before it was refused has changed the plan too,
    /// so the rebuild does not wait on success.
    fn planned(&mut self, result: Result<(), PlanError>) {
        self.status = match result {
            Ok(()) => self
                .store
                .save(&self.plan)
                .err()
                .map(|error| error.to_string()),
            Err(error) => Some(error.to_string()),
        };
        self.rebuild_view();
    }

    /// Writes the note draft onto whatever anchors the selection: an
    /// element's annotation, or - for a connection - the concrete
    /// dependencies behind it. A note on a rolled-up connection lands on
    /// every concrete dependency it stands for, so the note is findable at
    /// whatever cut shows any of them.
    fn save_note(&mut self) {
        let Some(selection) = self.selection.clone() else {
            return;
        };
        // An emptied note field clears the note.
        let note = Note::new(self.note_draft.clone()).ok();
        let result = match &selection {
            Selection::Node(id) => {
                let id = id.clone();
                if let Some(modification) = self.plan.modification_of(&id) {
                    let described = Modification {
                        note: note.clone(),
                        ..modification.clone()
                    };
                    self.plan.plan_modification(described);
                    Ok(())
                } else {
                    let subject = Subject::Element(id);
                    match &note {
                        Some(note) => self.plan.annotate(subject, note.clone()),
                        None => self.plan.clear_annotation(&subject),
                    }
                    Ok(())
                }
            }
            Selection::Edge(relation) => {
                let concrete = self.concrete_behind(relation);
                let status = status_of_group(&self.plan, &concrete);
                let mut result = Ok(());
                for concrete in &concrete {
                    match status {
                        // The additions folded into an existing run stand
                        // aside: an annotation talks about what exists.
                        EdgeStatus::Existing | EdgeStatus::PartiallySevered { .. } => {
                            if self.plan.plans_addition_of(concrete) {
                                continue;
                            }
                            let subject = Subject::Relation(concrete.clone());
                            match &note {
                                Some(note) => self.plan.annotate(subject, note.clone()),
                                None => self.plan.clear_annotation(&subject),
                            }
                        }
                        EdgeStatus::Severed => {
                            if !self.plan.plans_removal_of(concrete) {
                                continue;
                            }
                            result = result.and(self.plan.explain(
                                &ProposedChange::RemoveRelation(concrete.clone()),
                                note.clone(),
                            ));
                        }
                        EdgeStatus::Drawn => {
                            result = result.and(self.plan.explain(
                                &ProposedChange::AddRelation(concrete.clone()),
                                note.clone(),
                            ));
                        }
                    }
                }
                result
            }
        };
        self.planned(result);
    }

    /// Severs a rendered connection: proposes the removal of every concrete
    /// dependency behind it, so the mark holds at whatever cut those
    /// dependencies reattach. On a
    /// partly severed connection this completes the removal of the rest; on
    /// a drawn one it erases the additions instead.
    fn sever(&mut self, relation: &Relation) {
        let concrete = self.concrete_behind(relation);
        if concrete.is_empty() {
            self.status = Some("nothing stands behind that connection".to_owned());
            return;
        }
        if matches!(self.plan.standing_of(&concrete), GroupStanding::Added) {
            let mut result = Ok(());
            for concrete in &concrete {
                result = result.and(
                    self.plan
                        .retract(&ProposedChange::AddRelation(concrete.clone())),
                );
            }
            // The additions left the viewed graph, so the picture sheds the
            // connection, and with it the selection.
            self.planned(result);
            self.select(None);
            return;
        }
        let mut result = Ok(());
        for concrete in concrete {
            if self.plan.plans_addition_of(&concrete) || self.plan.plans_removal_of(&concrete) {
                continue;
            }
            result = result.and(self.plan.propose(ProposedChange::RemoveRelation(concrete)));
        }
        self.planned(result);
    }

    /// Withdraws every planned removal behind a rendered connection.
    fn restore(&mut self, relation: &Relation) {
        let planned: Vec<Relation> = self
            .concrete_behind(relation)
            .into_iter()
            .filter(|concrete| self.plan.plans_removal_of(concrete))
            .collect();
        if planned.is_empty() {
            self.status = Some("no removal is planned there".to_owned());
            return;
        }
        let mut result = Ok(());
        for concrete in planned {
            result = result.and(self.plan.retract(&ProposedChange::RemoveRelation(concrete)));
        }
        self.planned(result);
    }

    fn standing(&self, id: &ElementId) -> Standing {
        standing_of(&self.plan, &self.viewed, id)
    }

    /// Plans the removal of one element: the element itself, and with it
    /// everything it contains. The couplings that cross the border of what
    /// it holds are severed in the same act, because the element cannot
    /// leave while they stand.
    fn plan_removal(&mut self, id: &ElementId) {
        let mut result = Ok(());
        for change in self.plan.removal_of_element(id, &self.graph) {
            result = result.and(self.plan.propose(change));
        }
        self.planned(result);
    }

    /// Withdraws the planned removal of one element: the entry on the
    /// element, and every severing planned with it.
    fn restore_element(&mut self, id: &ElementId) {
        let planned = self.plan.planned_removal_of_element(id, &self.graph);
        if planned.is_empty() {
            self.status = Some("no removal is planned there".to_owned());
            return;
        }
        let mut result = Ok(());
        for change in planned {
            result = result.and(self.plan.retract(&change));
        }
        self.planned(result);
    }

    /// Plans a new element inside a boundary: a directory or a file inside a
    /// directory, a type or a function inside a file. The element enters the
    /// picture at once: the viewed architecture carries the plan's
    /// additions, so the reader draws dependencies to it and annotates it
    /// exactly as they would an element the sources declare.
    ///
    /// A name or a parent the plan refuses stays beside the field that asked,
    /// with the reason, until the reader asks again.
    fn add_element(&mut self, parent: &ElementId, kind: PlannedKind) {
        match self.addition_of(parent, kind) {
            Ok(changes) => self.plan_addition(changes),
            Err(reason) => self.addition.refused = Some(reason),
        }
    }

    /// What the plan gains to add the element the add field names, or why
    /// it cannot.
    fn addition_of(
        &self,
        parent: &ElementId,
        kind: PlannedKind,
    ) -> Result<Vec<ProposedChange>, String> {
        let name =
            ElementName::new(self.addition.name.trim()).map_err(|error| error.to_string())?;
        addition_of_element(&self.viewed, parent, kind, &name).map_err(|error| error.to_string())
    }

    fn plan_addition(&mut self, changes: Vec<ProposedChange>) {
        self.addition.refused = None;
        let Some(ProposedChange::AddElement(element)) = changes.first() else {
            return;
        };
        let added = element.id.clone();
        let mut result = Ok(());
        for change in changes {
            result = result.and(self.plan.propose(change));
        }
        let planned = result.is_ok();
        self.planned(result);
        if planned {
            self.addition.name.clear();
            if self.shows(&added) {
                let selection = Selection::Node(added);
                self.select(Some(selection.clone()));
                self.reveal(&selection);
            }
        }
    }

    /// Erases a planned element: the element, every planned element inside
    /// it, their containment, and every dependency drawn to or from any of
    /// them. A note on an erased element goes with it - the element it
    /// explains is gone.
    fn erase_element(&mut self, id: &ElementId) {
        let planned = self.plan.planned_addition_of_element(id, &self.viewed);
        if planned.is_empty() {
            self.status = Some("no addition is planned there".to_owned());
            return;
        }
        let mut result = Ok(());
        for change in planned {
            if let ProposedChange::AddElement(element) = &change {
                self.plan
                    .clear_annotation(&Subject::Element(element.id.clone()));
            }
            result = result.and(self.plan.retract(&change));
        }
        // The elements left the viewed graph, so the picture sheds their
        // boxes, and with them the selection.
        self.planned(result);
        self.select(None);
    }

    /// States that one element changes while staying where it is. Only an
    /// element the sources declare may be modified: an element that exists
    /// only in the plan carries whatever name and place the reader gave it,
    /// so the addition itself is what they edit.
    fn propose_modification(&mut self, subject: &ElementId, kind: ModificationKind) {
        let subject = subject.clone();
        if self.graph.element(&subject).is_none() {
            self.status = Some(format!(
                "{subject} exists only in the plan; change the planned element itself"
            ));
            return;
        }
        // A modification arriving on an element replaces whatever it
        // carried, so its old note explained a change that no longer stands.
        self.plan.plan_modification(Modification {
            subject,
            kind,
            note: None,
        });
        self.modifying = Modifying::Nothing;
        self.modification_draft.clear();
        // A renamed box carries longer text and needs a wider box.
        self.planned(Ok(()));
        if let Some(selection) = self.selection.clone() {
            self.select(Some(selection));
        }
    }

    fn plan_rename(&mut self, subject: &ElementId) {
        match ElementName::new(self.modification_draft.trim()) {
            Ok(to) => self.propose_modification(subject, ModificationKind::Rename { to }),
            Err(error) => self.status = Some(error.to_string()),
        }
    }

    /// States the elements one boundary splits into, read from a
    /// comma-separated list: the reader names the parts in one field, and
    /// each name goes through [`ElementName`] like every other name in the
    /// architecture.
    fn plan_split(&mut self, subject: &ElementId) {
        let named: Result<Vec<ElementName>, _> = self
            .modification_draft
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(ElementName::new)
            .collect();
        let parts = match named
            .map_err(|error| error.to_string())
            .and_then(|names| SplitParts::new(names).map_err(|error| error.to_string()))
        {
            Ok(parts) => parts,
            Err(reason) => {
                self.status = Some(reason);
                return;
            }
        };
        self.propose_modification(subject, ModificationKind::Split { into: parts });
    }

    /// Asks the reader for the element this one folds into. The pick happens
    /// on the canvas, exactly as drawing a dependency does: a merge names
    /// two boundaries, and the picture is where the second one is found.
    fn begin_merge(&mut self, subject: &ElementId) {
        let subject = subject.clone();
        if self.graph.element(&subject).is_none() {
            self.status = Some(format!(
                "{subject} exists only in the plan; change the planned element itself"
            ));
            return;
        }
        self.drawing = false;
        self.draw_source = None;
        self.merging = Some(subject);
    }

    fn complete_merge(&mut self, target: &ElementId) {
        let Some(subject) = self.merging.clone() else {
            return;
        };
        let target = target.clone();
        if target == subject {
            self.status = Some("an element cannot merge into itself".to_owned());
            return;
        }
        if self.graph.element(&target).is_none() {
            self.status = Some(format!(
                "{target} exists only in the plan; nothing can fold into it yet"
            ));
            return;
        }
        self.merging = None;
        self.propose_modification(&subject, ModificationKind::Merge { with: target });
    }

    fn discard_modification(&mut self, subject: &ElementId) {
        let subject = subject.clone();
        if self.plan.modification_of(&subject).is_none() {
            self.status = Some("no modification is planned there".to_owned());
            return;
        }
        self.plan.discard_modification(&subject);
        self.modifying = Modifying::Nothing;
        self.modification_draft.clear();
        self.planned(Ok(()));
        if let Some(selection) = self.selection.clone() {
            self.select(Some(selection));
        }
    }

    /// How many planned elements sit inside a planned one. Erasing the
    /// boundary erases them with it, and the button says so beforehand.
    fn planned_inside(&self, id: &ElementId) -> usize {
        self.plan
            .planned_addition_of_element(id, &self.viewed)
            .iter()
            .filter(|change| matches!(change, ProposedChange::AddElement(_)))
            .count()
            .saturating_sub(1)
    }

    fn draw_edge(&mut self, from: ElementId, to: ElementId) {
        let relation = Relation {
            from,
            to,
            kind: RelationKind::DependsOn,
        };
        if edge_exists(&self.scene, &relation) {
            self.status = Some("that dependency already exists".to_owned());
            return;
        }
        if relation.from == relation.to {
            self.status = Some("a boundary cannot depend on itself".to_owned());
            return;
        }
        if self.graph.relations().any(|r| *r == relation) {
            self.status = Some("that dependency already exists".to_owned());
            return;
        }
        match self
            .plan
            .propose(ProposedChange::AddRelation(relation.clone()))
        {
            Ok(()) => {
                // The addition enters the viewed graph, and the lens rolls
                // it up like any other dependency; the selection follows the
                // connection that carries it here.
                self.planned(Ok(()));
                let rendered = self.rendered_for(&relation);
                self.select(rendered.map(Selection::Edge));
            }
            Err(error) => self.planned(Err(error)),
        }
    }

    /// The rendered connection carrying one concrete relation at this cut:
    /// the rolled-up edge whose provenance holds it. None while the relation
    /// is interior to one boundary.
    fn rendered_for(&self, concrete: &Relation) -> Option<Relation> {
        let scene = self.scene.as_ref().ok()?;
        scene
            .view
            .provenance
            .iter()
            .find(|(_, behind)| behind.contains(concrete))
            .map(|(edge, _)| edge.clone())
    }

    fn handle(&mut self, ui: &egui::Ui, action: CanvasAction) {
        self.status = None;
        match action {
            CanvasAction::Node(id) => {
                if self.merging.is_some() {
                    self.complete_merge(&id);
                } else if self.drawing {
                    match self.draw_source.take() {
                        None => self.draw_source = Some(id),
                        Some(source) if source == id => {}
                        Some(source) => {
                            self.drawing = false;
                            self.draw_edge(source, id);
                        }
                    }
                } else {
                    self.select(Some(Selection::Node(id)));
                }
            }
            // Opening a boundary answers the question the reader just asked
            // of it, so the boundary stays selected under the new picture.
            CanvasAction::Expand(id) => {
                if !self.drawing && self.merging.is_none() {
                    self.select(Some(Selection::Node(id.clone())));
                    // A reader who already knows they want the whole depth
                    // says so with shift, instead of clicking down layer by
                    // layer.
                    if ui.input(|input| input.modifiers.shift) {
                        self.expand_fully(&id);
                    } else {
                        self.expand(&id);
                    }
                }
            }
            CanvasAction::Edge(relation) => {
                self.select(Some(Selection::Edge(relation)));
            }
            CanvasAction::Background => {
                self.draw_source = None;
                self.select(None);
            }
        }
    }
}

/// How the plan stands toward one element of the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    /// The architecture holds it and the plan leaves it alone.
    Existing,
    /// Planned for removal, by the entry on this element or on a boundary
    /// above it: a removal takes everything the element holds with it, so
    /// the root of the removal is what a restore acts on.
    Removed { root: ElementId },
    /// The element exists only in the plan.
    Added,
}

/// How the plan stands toward one box of the picture.
///
/// A removal reaches everything inside the boundary it names, so the answer
/// follows the containment of the viewed architecture rather than the plan's
/// entries alone: one entry marks a whole subtree, and nothing inside it
/// needs an entry of its own.
fn standing_of(plan: &Plan, viewed: &ArchitectureGraph, id: &ElementId) -> Standing {
    if let Some(root) = plan.removal_root_of(id, viewed) {
        return Standing::Removed { root };
    }
    if plan.plans_addition_of_element(id) {
        return Standing::Added;
    }
    Standing::Existing
}

/// What the plan does to each box of one picture. A box the plan leaves
/// alone stays out of the answer, so the canvas paints it as it always did.
///
/// What is going and what is arriving answer before what merely changes: an
/// element on its way out is not renamed, it is removed, and that is the
/// story the reader must read off the box.
fn node_statuses(
    view: &ArchitectureGraph,
    viewed: &ArchitectureGraph,
    plan: &Plan,
) -> BTreeMap<ElementId, NodeStatus> {
    view.elements()
        .filter_map(|element| {
            let status = match standing_of(plan, viewed, &element.id) {
                Standing::Removed { .. } => NodeStatus::Removed,
                Standing::Added => NodeStatus::Added,
                Standing::Existing => {
                    plan.modification_of(&element.id)?;
                    NodeStatus::Modified
                }
            };
            Some((element.id.clone(), status))
        })
        .collect()
}

/// Every connection one frame draws, with what the plan says about each.
///
/// The status of a connection derives from the concrete dependencies behind
/// it, never from the connection's own name: the name changes with every
/// cut, the dependencies do not, so a planned removal keeps its mark when a
/// boundary opens and the same dependencies reattach elsewhere.
fn edge_visuals(view: &BoundaryView, plan: &Plan) -> Vec<EdgeVisual> {
    view.provenance
        .keys()
        .map(|relation| {
            let concrete = view.concrete_behind(relation);
            let status = status_of_group(plan, &concrete);
            EdgeVisual {
                relation: relation.clone(),
                status,
                annotated: note_behind(plan, status, &concrete).is_some(),
                weight: weight_of(plan, status, &concrete),
            }
        })
        .collect()
}

fn status_of_group(plan: &Plan, concrete: &BTreeSet<Relation>) -> EdgeStatus {
    match plan.standing_of(concrete) {
        GroupStanding::Untouched => EdgeStatus::Existing,
        GroupStanding::Added => EdgeStatus::Drawn,
        GroupStanding::Removed => EdgeStatus::Severed,
        GroupStanding::PartlyRemoved { removed, of } => EdgeStatus::PartiallySevered {
            severed: removed,
            total: of,
        },
    }
}

/// How many concrete dependencies one rendered edge stands for: what the
/// architecture carries behind it, or - drawn - what the plan proposes. An
/// edge with nothing recorded behind it still stands for the one dependency
/// it is.
fn weight_of(plan: &Plan, status: EdgeStatus, concrete: &BTreeSet<Relation>) -> usize {
    let counted = match status {
        EdgeStatus::Drawn => concrete.len(),
        _ => concrete
            .iter()
            .filter(|relation| !plan.plans_addition_of(relation))
            .count(),
    };
    counted.max(1)
}

/// The note a rendered edge shows, read from the concrete dependencies
/// behind it: the plan's rationale where the connection is planned, the
/// annotation where it merely exists. Several dependencies can carry notes;
/// the first in relation order answers, and saving a note writes them all
/// alike again.
fn note_behind<'p>(
    plan: &'p Plan,
    status: EdgeStatus,
    concrete: &BTreeSet<Relation>,
) -> Option<&'p Note> {
    concrete.iter().find_map(|relation| match status {
        EdgeStatus::Drawn => plan.note_of(&ProposedChange::AddRelation(relation.clone())),
        EdgeStatus::Severed => plan.note_of(&ProposedChange::RemoveRelation(relation.clone())),
        EdgeStatus::Existing | EdgeStatus::PartiallySevered { .. } => {
            if plan.plans_addition_of(relation) {
                None
            } else {
                plan.annotation_of(&Subject::Relation(relation.clone()))
            }
        }
    })
}

fn edge_exists(scene: &Result<Scene, String>, relation: &Relation) -> bool {
    scene
        .as_ref()
        .is_ok_and(|scene| scene.view.graph.relations().any(|r| r == relation))
}

/// Which story the window tells: the architecture as it stands, or what
/// changed between two versions of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Explore,
    Compare,
}

/// The modes, in the order the rail lists them, with the key each answers
/// to and what it says of itself.
const MODES: [(Mode, &str, &str, egui::Key); 2] = [
    (
        Mode::Explore,
        "Explore",
        "Explore and annotate the architecture. F1.",
        egui::Key::F1,
    ),
    (
        Mode::Compare,
        "Compare",
        "See what changes between two versions. F2.",
        egui::Key::F2,
    ),
];

/// How wide the mode rail stands: room for the longer of two words and
/// nothing more, because the rail is a signpost rather than a panel.
const RAIL_WIDTH: f32 = 96.0;

struct CutawayApp {
    opener: ProjectOpener,
    repository: Option<PathBuf>,
    /// Delivers the folder chosen in the system picker; Some while a picker
    /// dialog is open.
    picker: Option<mpsc::Receiver<Option<PathBuf>>>,
    mode: Mode,
    session: Option<Result<Session, OpenProjectError>>,
    /// The versions of the open project and the way to read one. It answers
    /// for the whole project, so it stands beside the comparison rather than
    /// inside it and outlives every pair the reader puts against each other.
    history: Option<compare::History>,
    /// The comparison in front of the reader, built on the frame that first
    /// shows it and thrown away when another project opens.
    compare: Option<Result<compare::CompareSession, String>>,
}

impl CutawayApp {
    fn new(opener: ProjectOpener) -> Self {
        Self {
            opener,
            repository: None,
            picker: None,
            mode: Mode::default(),
            session: None,
            history: None,
            compare: None,
        }
    }

    /// Opens the system folder picker on a helper thread: the dialog blocks
    /// until the user chooses, and the GUI thread must keep painting.
    fn pick_repository(&mut self, context: egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let start_in = self.repository.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::AsyncFileDialog::new().set_title("Open a git repository");
            if let Some(directory) = start_in {
                dialog = dialog.set_directory(directory);
            }
            let choice = pollster::block_on(dialog.pick_folder());
            let _ = sender.send(choice.map(|folder| folder.path().to_path_buf()));
            context.request_repaint();
        });
        self.picker = Some(receiver);
    }

    fn receive_picked_repository(&mut self) {
        let Some(receiver) = self.picker.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Some(path)) => {
                let opened = (self.opener)(&path);
                // A new project is a new history and a new comparison: the
                // ones standing spoke about another repository.
                self.history = None;
                self.compare = None;
                self.session = Some(match opened {
                    Ok(project) => {
                        self.history = Some(compare::History::new(
                            project.versions,
                            project.inspect_version,
                        ));
                        Ok(Session::open(
                            project.graph,
                            project.gaps,
                            &project.plan,
                            project.store,
                        ))
                    }
                    Err(error) => Err(error),
                });
                self.repository = Some(path);
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {}
            Err(mpsc::TryRecvError::Empty) => self.picker = Some(receiver),
        }
    }

    /// Whether a search palette stands open over the picture. An open
    /// palette owns every key of the frame, so the shell's own keys wait.
    fn searching(&self) -> bool {
        match self.mode {
            Mode::Explore => {
                matches!(&self.session, Some(Ok(session)) if session.palette.is_open())
            }
            Mode::Compare => {
                matches!(&self.compare, Some(Ok(comparison)) if comparison.searching())
            }
        }
    }

    /// What the toolbar offers: the repository, and whatever the mode of
    /// the moment reads it through.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let picking = self.picker.is_some();
                if ui
                    .add_enabled(
                        !picking,
                        egui::Button::new(format!("Open repository{}", glyph::ELLIPSIS)),
                    )
                    .clicked()
                {
                    self.pick_repository(ui.ctx().clone());
                }
                if let Some(repository) = &self.repository {
                    ui.label(repository.display().to_string());
                }
                match self.mode {
                    Mode::Explore => {
                        if let Some(Ok(session)) = &mut self.session {
                            project_tools(ui, session);
                        }
                    }
                    Mode::Compare => {
                        if let Some((history, Ok(comparison))) =
                            comparing(self.history.as_ref(), &mut self.compare)
                        {
                            compare::tools(ui, history, comparison);
                        }
                    }
                }
            });
        });
    }

    /// The switches of the picture in front of the reader, under the toolbar
    /// and over everything else: what the picture shows is decided before
    /// the picture is read.
    fn switches(&mut self, ui: &mut egui::Ui) {
        match self.mode {
            Mode::Explore => {
                if let Some(Ok(session)) = &mut self.session
                    && let Some(flip) = switches::panel(ui, &session.cut, &session.board)
                {
                    session.flip(&flip);
                }
            }
            Mode::Compare => {
                if let Some((_, Ok(comparison))) =
                    comparing(self.history.as_ref(), &mut self.compare)
                {
                    compare::switches(ui, comparison);
                }
            }
        }
    }

    /// The panel beside the picture. Nothing opened yet leaves it nothing
    /// to show, and an empty panel beside an empty canvas reads as a broken
    /// window: the invitation in the middle carries the whole of it instead.
    fn details(&mut self, ui: &mut egui::Ui) {
        let stands = match self.mode {
            Mode::Explore => self.session.is_some(),
            Mode::Compare => self.history.is_some(),
        };
        if !stands {
            return;
        }
        egui::Panel::right("inspector")
            .default_size(280.0)
            .show(ui, |ui| match self.mode {
                Mode::Explore => match &mut self.session {
                    Some(Err(error)) => failure(ui, &whole_reason(error)),
                    Some(Ok(session)) => inspector::show(ui, session),
                    None => {}
                },
                Mode::Compare => match comparing(self.history.as_ref(), &mut self.compare) {
                    Some((_, Ok(comparison))) => compare::panel(ui, comparison),
                    Some((_, Err(reason))) => failure(ui, reason),
                    None => {}
                },
            });
    }

    /// The picture itself, and the invitation that stands where there is
    /// none.
    fn canvas(&mut self, ui: &mut egui::Ui) {
        let picking = self.picker.is_some();
        let mut asked_to_open = false;
        egui::CentralPanel::default().show(ui, |ui| match self.mode {
            Mode::Explore => match &mut self.session {
                Some(Ok(session)) => picture(ui, session),
                // A repository that failed to open leaves the invitation
                // standing: the reader reads the reason beside it and picks
                // another one from here.
                None | Some(Err(_)) => asked_to_open = invitation(ui, picking),
            },
            Mode::Compare => match comparing(self.history.as_ref(), &mut self.compare) {
                Some((_, Ok(comparison))) => compare::picture(ui, comparison),
                Some((_, Err(reason))) => {
                    ui.colored_label(ui.visuals().error_fg_color, reason.as_str());
                }
                // Compare with no project open asks the same question
                // Explore does, so it asks it the same way.
                None => asked_to_open = invitation(ui, picking),
            },
        });
        if asked_to_open {
            self.pick_repository(ui.ctx().clone());
        }
    }

    /// The palette and the keys that stand over the picture. They come
    /// after the panels, so an open palette takes this frame's keys before
    /// any widget of the next one reads them.
    fn overlays(&mut self, ui: &mut egui::Ui) {
        match self.mode {
            Mode::Explore => {
                if let Some(Ok(session)) = &mut self.session {
                    explore_overlay(ui.ctx(), session);
                }
            }
            Mode::Compare => {
                if let Some((_, Ok(comparison))) =
                    comparing(self.history.as_ref(), &mut self.compare)
                {
                    compare::overlay(ui.ctx(), comparison);
                }
            }
        }
        // The palette owns every key while it stands open, so the modes
        // answer only once it is closed, exactly as the picture's own keys
        // do.
        if !self.searching()
            && let Some(mode) = mode_requested(ui.ctx())
        {
            self.mode = mode;
        }
    }
}

/// The comparison of the open project, together with the history it reads.
/// The first frame that asks for one builds it, which inspects two versions
/// of the sources and blocks the UI thread while it does - exactly as
/// opening the project already does. None while no project is open.
fn comparing<'a>(
    history: Option<&'a compare::History>,
    compare: &'a mut Option<Result<compare::CompareSession, String>>,
) -> Option<(
    &'a compare::History,
    &'a mut Result<compare::CompareSession, String>,
)> {
    let history = history?;
    let built = compare.get_or_insert_with(|| compare::CompareSession::build(history));
    Some((history, built))
}

/// The rail that names the two modes. It stands whether or not a project is
/// open: it is the map of what the window does, and a reader meets it
/// before anything else.
fn mode_rail(ui: &mut egui::Ui, mode: &mut Mode) {
    egui::Panel::left("modes")
        .resizable(false)
        .default_size(RAIL_WIDTH)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                for (candidate, label, hint, _) in MODES {
                    if ui
                        .selectable_label(*mode == candidate, label)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        *mode = candidate;
                    }
                }
            });
        });
}

/// Which mode this frame's keys ask for, and None while they ask for
/// neither.
fn mode_requested(ctx: &egui::Context) -> Option<Mode> {
    ctx.input_mut(|input| {
        MODES
            .into_iter()
            .find(|(_, _, _, key)| input.consume_key(egui::Modifiers::NONE, *key))
            .map(|(mode, _, _, _)| mode)
    })
}

/// The search and the keys that stand over the explored picture.
fn explore_overlay(ctx: &egui::Context, session: &mut Session) {
    let found = palette::show(ctx, &mut session.palette, &session.viewed, session.viewport);
    if let Some(hit) = found {
        session.locate(&hit);
    }
    // The keys reach the picture only after the palette had every one of
    // this frame: an open palette answers to keys of its own, and a digit
    // typed into its field is part of a name.
    if session.palette.is_open() {
        return;
    }
    if let Some(request) = switches::requested(ctx, &session.board) {
        obey(session, request);
    }
    if camera::refit_requested(ctx) {
        session.refit();
    }
    if focus_requested(ctx)
        && let Some(Selection::Node(id)) = session.selection.clone()
    {
        session.focus(&id);
    }
    // A mode that waits for a click on the picture must be leavable without
    // one, and Escape is the key that leaves. With no mode waiting, Escape
    // leaves the scope instead: it is the one key that steps back out of
    // wherever the reader went, and only one thing is ever there to step
    // out of.
    if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        let waiting = session.drawing || session.draw_source.is_some() || session.merging.is_some();
        session.drawing = false;
        session.draw_source = None;
        session.merging = None;
        if !waiting {
            session.unfocus();
        }
    }
}

impl eframe::App for CutawayApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive_picked_repository();
        // The rail comes first, so the reader meets the choice of mode
        // before the tools of whichever mode stands.
        mode_rail(ui, &mut self.mode);
        self.toolbar(ui);
        self.switches(ui);
        self.details(ui);
        self.canvas(ui);
        // The palette floats over everything and takes its keys before any
        // widget of the next frame reads them, so it comes after the panels
        // and beside the picture rather than inside it.
        self.overlays(ui);
    }
}

/// Carries out what a key or a toolbar button asked of the picture.
fn obey(session: &mut Session, request: switches::Request) {
    match request {
        switches::Request::Flip(flip) => session.flip(&flip),
        switches::Request::OpenLayer => session.open_layer(),
        switches::Request::CloseLayer => session.close_layer(),
    }
}

/// Whether this frame's keys ask to scope the picture to the selection.
///
/// F is the first letter of what it does, and it commands only while no text
/// field holds the keyboard: in a note or a name, F is a letter. The search
/// takes ctrl+F before this reads anything, so the two never contend.
fn focus_requested(ctx: &egui::Context) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }
    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F))
}

/// The empty canvas, before an architecture stands on it. A dark expanse
/// with a small button in the corner says neither what the window is for nor
/// where to begin, so the middle of the canvas names the tool, says what it
/// does, and offers the one act that starts the work. Answers whether the
/// reader asked for the repository picker.
fn invitation(ui: &mut egui::Ui, picking: bool) -> bool {
    let mut asked = false;
    ui.vertical_centered(|ui| {
        // The invitation sits above the middle, where the eye lands before
        // it searches.
        ui.add_space(ui.available_height() * 0.3);
        ui.heading("Cutaway");
        ui.label(
            egui::RichText::new(
                "See a repository as boundaries and the dependencies that cross them.",
            )
            .weak(),
        );
        ui.add_space(ui.spacing().item_spacing.y * 2.0);
        asked = ui
            .add_enabled(
                !picking,
                egui::Button::new(format!("Open a repository{}", glyph::ELLIPSIS)),
            )
            .clicked();
    });
    asked
}

/// What the toolbar offers about an open project: where the picture cuts,
/// the modes that wait for a click on it, the ways to move through it, and
/// what the last act answered.
///
/// A mode that waits for a click names itself here and nowhere else, so a
/// reader whose next click means something unusual reads that in one place -
/// and leaves the mode by clicking the same label again.
fn project_tools(ui: &mut egui::Ui, session: &mut Session) {
    ui.separator();
    if let Some(request) = switches::layer_buttons(ui) {
        obey(session, request);
    }
    // How deep the reader's openings reach, so the buttons alone never
    // misname the picture.
    let open = session
        .scene
        .as_ref()
        .map(|scene| scene.view.open.len())
        .unwrap_or_default();
    if let Some(standing) = switches::standing(open) {
        ui.label(egui::RichText::new(standing).weak().small());
    }
    // A scoped picture leaves the rest of the project out, and a reader who
    // forgets that reads a whole project into one directory. The scope
    // therefore names itself beside the frontier, where the picture's own
    // terms stand, together with the way back out.
    if let Some(scope) = session.cut.scope.clone() {
        ui.separator();
        let name = session.qualified(&scope);
        ui.label(format!("Focused on {name}"));
        if ui
            .button("Show everything")
            .on_hover_text("Put the whole project back in the picture. Esc.")
            .clicked()
        {
            session.unfocus();
        }
    }
    ui.separator();
    let label = if session.drawing {
        match &session.draw_source {
            None => "Drawing: pick the dependent",
            Some(_) => "Drawing: pick the dependency",
        }
    } else {
        "Draw dependency"
    };
    if ui.selectable_label(session.drawing, label).clicked() {
        session.drawing = !session.drawing;
        session.draw_source = None;
        session.merging = None;
    }
    // A merge is asked for on the panel and answered on the canvas, so the
    // toolbar says what the next click means.
    if let Some(subject) = session.merging.clone() {
        let folds = session.qualified(&subject);
        if ui
            .selectable_label(true, "Merging: pick the element to merge into")
            .on_hover_text(format!(
                "{folds} folds into the element you pick. Esc cancels."
            ))
            .clicked()
        {
            session.merging = None;
        }
    }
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

/// The boundary canvas, and what a click on it does.
fn picture(ui: &mut egui::Ui, session: &mut Session) {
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
            draw_source: session.draw_source.as_ref(),
        },
        &mut session.camera,
        &mut session.strokes,
    );
    if let Some(action) = action {
        session.handle(ui, action);
    }
}

#[cfg(test)]
mod tests {
    use cutaway_inspection::ports::source_analyzer::GapReason;
    use cutaway_inspection::ports::source_tree::SourceTreeError;
    use cutaway_planning::ports::plan_store::PlanStoreError;
    use eframe::egui::emath::TSTransform;
    use eframe::egui::{pos2, vec2};

    use cutaway_architecture::{AnalyzerName, DeclarationKind, Element};

    use super::*;
    use crate::fixture::{depends, graph_of, id};
    use crate::label::{Aside, FileCount};
    use crate::layout::Nested;

    /// Whatever an adapter puts behind a step of the opening, however deep
    /// its own causes go. The GUI never learns these types; the walker must
    /// reach the bottom of them all the same.
    #[derive(Debug, thiserror::Error)]
    #[error("cannot read cutaway.json")]
    struct StoreFailure {
        source: Corruption,
    }

    #[derive(Debug, thiserror::Error)]
    #[error("unexpected token at line 3")]
    struct Corruption;

    #[test]
    fn a_failure_reads_out_to_the_last_cause_under_it() {
        let failure = OpenProjectError::Plan {
            source: Box::new(StoreFailure { source: Corruption }),
        };

        assert_eq!(
            whole_reason(&failure),
            "cannot load the plan: cannot read cutaway.json: unexpected token at line 3",
            "the headline names the step that stopped; only the causes under it name the file"
        );
    }

    #[test]
    fn a_link_that_only_passes_its_cause_along_is_not_read_twice() {
        let failure = OpenProjectError::Inspection {
            source: InspectionError::Source(SourceTreeError::Unreadable {
                source: Box::new(std::io::Error::other("permission denied")),
            }),
        };

        assert_eq!(
            whole_reason(&failure),
            "cannot read the architecture: cannot read the source tree: permission denied"
        );
    }

    fn unread(path: &str, reason: GapReason) -> DeclaredGap {
        unread_by("Alpha", path, reason)
    }

    fn unread_by(analyzer: &str, path: &str, reason: GapReason) -> DeclaredGap {
        DeclaredGap {
            analyzer: cutaway_architecture::AnalyzerName::new(analyzer).unwrap(),
            path: SourcePath::new(path).unwrap(),
            reason,
        }
    }

    #[test]
    fn a_partial_read_counts_the_files_and_says_what_it_costs_the_picture() {
        let one = partial_read(&[unread("src/one.rs", GapReason::NonUtf8Text)]);
        assert!(one.starts_with("1 file "), "{one}");
        assert!(
            one.contains("what it holds"),
            "a single file is spoken of in the singular: {one}"
        );
        assert!(
            one.contains("end of this panel"),
            "the warning says where the files themselves are named: {one}"
        );

        let several = partial_read(&[
            unread("src/one.rs", GapReason::NonUtf8Text),
            unread("src/two.rs", GapReason::NonUtf8Text),
            unread("src/three.rs", GapReason::NonUtf8Text),
            unread("src/four.rs", GapReason::NonUtf8Text),
        ]);
        assert!(several.starts_with("4 files "), "{several}");
        assert!(several.contains("what they hold"), "{several}");
        assert!(
            !several.contains("fail") && !several.contains("error"),
            "a gap is a declared limit of the reading, not a failure: {several}"
        );
    }

    #[test]
    fn a_file_that_stopped_the_reading_twice_is_still_one_file() {
        let twice = partial_read(&[
            unread(
                "src/contested.rs",
                GapReason::ConflictingDefinitions {
                    other: SourcePath::new("src/contested/mod.rs").unwrap(),
                },
            ),
            unread(
                "src/contested.rs",
                GapReason::SyntaxErrors {
                    line: 4,
                    column: 1,
                    regions: 1,
                },
            ),
        ]);

        assert!(
            twice.starts_with("1 file "),
            "the count is of files to go and open, not of reasons: {twice}"
        );
    }

    /// Two boxes in opposite corners of a world, and nothing else.
    fn layout() -> Layout {
        Layout {
            rects: BTreeMap::from([
                (
                    id("a"),
                    Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0)),
                ),
                (
                    id("b"),
                    Rect::from_min_size(pos2(600.0, 400.0), vec2(40.0, 20.0)),
                ),
            ]),
            containers: Vec::new(),
            leaves: vec![
                Nested {
                    id: id("a"),
                    depth: 0,
                },
                Nested {
                    id: id("b"),
                    depth: 0,
                },
            ],
        }
    }

    #[test]
    fn a_selected_boundary_asks_for_its_own_box() {
        assert_eq!(
            subject_of(&layout(), &Selection::Node(id("a"))),
            Some(layout().rects[&id("a")])
        );
    }

    #[test]
    fn a_selected_connection_asks_for_both_of_its_ends() {
        assert_eq!(
            subject_of(&layout(), &Selection::Edge(depends("a", "b"))),
            Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(640.0, 420.0))),
            "the run between the boxes is the subject, not either end of it"
        );
    }

    #[test]
    fn a_connection_with_one_end_in_the_picture_asks_for_that_end() {
        assert_eq!(
            subject_of(&layout(), &Selection::Edge(depends("a", "elsewhere"))),
            Some(layout().rects[&id("a")])
        );
    }

    #[test]
    fn nothing_the_picture_draws_asks_for_nothing() {
        assert_eq!(
            subject_of(&layout(), &Selection::Node(id("elsewhere"))),
            None
        );
    }

    /// a ⊃ {a/one.rs, a/two.rs}, b ⊃ {b/one.rs}, with both files of a
    /// depending on b/one.rs.
    fn two_directories() -> ArchitectureGraph {
        graph_of(
            &["a", "b", "a/one.rs", "a/two.rs", "b/one.rs"],
            &[("a", "a/one.rs"), ("a", "a/two.rs"), ("b", "b/one.rs")],
            &[("a/one.rs", "b/one.rs"), ("a/two.rs", "b/one.rs")],
        )
    }

    /// A cut with the named boundaries open and every switch on.
    fn opened<const N: usize>(open: [&str; N]) -> Cut {
        let mut cut = Cut::whole();
        cut.open = open.into_iter().map(id).collect();
        cut
    }

    fn visuals(graph: &ArchitectureGraph, plan: &Plan, cut: &Cut) -> Vec<EdgeVisual> {
        let view = boundary_view(&plan.viewed_architecture(graph), cut).unwrap();
        edge_visuals(&view, plan)
    }

    fn statuses(
        graph: &ArchitectureGraph,
        plan: &Plan,
        cut: &Cut,
    ) -> BTreeMap<ElementId, NodeStatus> {
        let viewed = plan.viewed_architecture(graph);
        let view = boundary_view(&viewed, cut).unwrap();
        node_statuses(&view.graph, &viewed, plan)
    }

    fn removing_directory_a() -> Plan {
        let mut plan = Plan::new();
        for change in Plan::new().removal_of_element(&id("a"), &two_directories()) {
            plan.propose(change).unwrap();
        }
        plan
    }

    #[test]
    fn a_boundary_planned_for_removal_marks_everything_inside_it() {
        let statuses = statuses(
            &two_directories(),
            &removing_directory_a(),
            &opened(["a", "b"]),
        );
        for inside in ["a", "a/one.rs", "a/two.rs"] {
            assert_eq!(
                statuses.get(&id(inside)),
                Some(&NodeStatus::Removed),
                "{inside} goes with the directory that holds it"
            );
        }
        assert_eq!(statuses.get(&id("b")), None);
        assert_eq!(statuses.get(&id("b/one.rs")), None);
    }

    fn modifying(plan: &mut Plan, subject: &str, kind: ModificationKind) {
        plan.plan_modification(Modification {
            subject: id(subject),
            kind,
            note: None,
        });
    }

    #[test]
    fn a_boundary_the_plan_modifies_is_marked_where_it_stands() {
        let mut plan = Plan::new();
        modifying(
            &mut plan,
            "a",
            ModificationKind::Rename {
                to: ElementName::new("engine").unwrap(),
            },
        );

        let statuses = statuses(&two_directories(), &plan, &opened(["a", "b"]));
        assert_eq!(statuses.get(&id("a")), Some(&NodeStatus::Modified));
        assert_eq!(
            statuses.get(&id("a/one.rs")),
            None,
            "a modification speaks about the element it names and nothing inside it"
        );
    }

    #[test]
    fn a_boundary_on_its_way_out_reads_as_removed_however_it_was_modified() {
        let mut plan = removing_directory_a();
        modifying(&mut plan, "a", ModificationKind::Rework);

        let statuses = statuses(&two_directories(), &plan, &opened(["a", "b"]));
        assert_eq!(
            statuses.get(&id("a")),
            Some(&NodeStatus::Removed),
            "what is going is the story, not what it would have become"
        );
    }

    fn planning_a_file(parent: &str, name: &str) -> Plan {
        let mut plan = Plan::new();
        let graph = two_directories();
        for change in addition_of_element(
            &graph,
            &id(parent),
            PlannedKind::File,
            &ElementName::new(name).unwrap(),
        )
        .unwrap()
        {
            plan.propose(change).unwrap();
        }
        plan
    }

    #[test]
    fn a_planned_element_stands_in_the_picture_marked_as_planned() {
        let plan = planning_a_file("a", "wiring.rs");
        let statuses = statuses(&two_directories(), &plan, &opened(["a", "b"]));
        assert_eq!(statuses.get(&id("a/wiring.rs")), Some(&NodeStatus::Added));
    }

    #[test]
    fn a_dependency_drawn_to_a_planned_element_draws_at_every_cut() {
        let mut plan = planning_a_file("a", "wiring.rs");
        plan.propose(ProposedChange::AddRelation(depends(
            "b/one.rs",
            "a/wiring.rs",
        )))
        .unwrap();
        let graph = two_directories();

        let fine = visuals(&graph, &plan, &opened(["a", "b"]));
        assert!(
            fine.iter()
                .any(|edge| edge.relation == depends("b/one.rs", "a/wiring.rs")
                    && edge.status == EdgeStatus::Drawn),
            "the planned element is in the viewed graph, so the lens draws to it: {fine:?}"
        );

        let coarse = visuals(&graph, &plan, &Cut::whole());
        assert!(
            coarse
                .iter()
                .any(|edge| edge.relation == depends("b", "a") && edge.status == EdgeStatus::Drawn),
            "and rolls it up to the directories exactly as a concrete one: {coarse:?}"
        );
    }

    fn removing(relations: &[Relation]) -> Plan {
        let mut plan = Plan::new();
        for relation in relations {
            plan.propose(ProposedChange::RemoveRelation(relation.clone()))
                .unwrap();
        }
        plan
    }

    #[test]
    fn a_connection_with_every_dependency_severed_draws_as_severed() {
        let plan = removing(&[
            depends("a/one.rs", "b/one.rs"),
            depends("a/two.rs", "b/one.rs"),
        ]);
        let edges = visuals(&two_directories(), &plan, &Cut::whole());
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].status, EdgeStatus::Severed);
        assert_eq!(edges[0].weight, 2);
    }

    #[test]
    fn a_connection_with_part_of_its_dependencies_severed_draws_the_partial_mark() {
        let plan = removing(&[depends("a/one.rs", "b/one.rs")]);
        let edges = visuals(&two_directories(), &plan, &Cut::whole());
        assert_eq!(
            edges[0].status,
            EdgeStatus::PartiallySevered {
                severed: 1,
                total: 2
            }
        );
    }

    #[test]
    fn a_planned_removal_keeps_its_mark_when_the_target_boundary_opens() {
        let plan = removing(&[
            depends("a/one.rs", "b/one.rs"),
            depends("a/two.rs", "b/one.rs"),
        ]);
        let edges = visuals(&two_directories(), &plan, &opened(["b"]));
        assert_eq!(edges.len(), 1);
        assert_eq!(
            edges[0].relation,
            depends("a", "b/one.rs"),
            "the same dependencies reattach to the file the boundary opened onto"
        );
        assert_eq!(edges[0].status, EdgeStatus::Severed);
    }

    #[test]
    fn a_drawn_dependency_draws_at_every_cut() {
        let mut graph = two_directories();
        for from in ["a/one.rs", "a/two.rs"] {
            graph.remove_relation(&depends(from, "b/one.rs")).unwrap();
        }
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(depends("a/one.rs", "b/one.rs")))
            .unwrap();

        let coarse = visuals(&graph, &plan, &Cut::whole());
        assert_eq!(coarse.len(), 1);
        assert_eq!(coarse[0].relation, depends("a", "b"));
        assert_eq!(coarse[0].status, EdgeStatus::Drawn);

        let fine = visuals(&graph, &plan, &opened(["a", "b"]));
        assert_eq!(fine.len(), 1);
        assert_eq!(fine[0].relation, depends("a/one.rs", "b/one.rs"));
        assert_eq!(fine[0].status, EdgeStatus::Drawn);
    }

    #[test]
    fn a_drawn_dependency_naming_an_open_frame_still_draws() {
        let mut graph = two_directories();
        for from in ["a/one.rs", "a/two.rs"] {
            graph.remove_relation(&depends(from, "b/one.rs")).unwrap();
        }
        let mut plan = Plan::new();
        plan.propose(ProposedChange::AddRelation(depends("a/one.rs", "b")))
            .unwrap();

        let edges = visuals(&graph, &plan, &opened(["a", "b"]));
        assert_eq!(
            edges.len(),
            1,
            "the whole-frame addition attaches to the frame's border like any dependency"
        );
        assert_eq!(edges[0].relation, depends("a/one.rs", "b"));
        assert_eq!(edges[0].status, EdgeStatus::Drawn);
    }

    #[test]
    fn a_note_about_a_split_connection_names_both_of_its_old_ends() {
        let note = following_a_piece(
            "cutaway-gui",
            "cutaway-architecture",
            &Piece {
                carried: 4,
                whole: 11,
            },
        );

        assert_eq!(
            note,
            format!(
                "Following cutaway-gui {} cutaway-architecture: largest piece in this \
                 picture, 4 of 11 dependencies.",
                glyph::OUTWARD
            )
        );
    }

    /// A store that keeps nothing: a session must be able to save its plan
    /// somewhere, and what the picture shows does not depend on where.
    struct Nowhere;

    impl PlanStore for Nowhere {
        fn load(&self) -> Result<Option<Plan>, PlanStoreError> {
            Ok(None)
        }

        fn save(&self, _plan: &Plan) -> Result<(), PlanStoreError> {
            Ok(())
        }
    }

    /// A session over [`two_directories`] with an empty plan, both
    /// directories closed, read whole.
    fn session() -> Session {
        Session::open(
            two_directories(),
            Vec::new(),
            &Plan::new(),
            Box::new(Nowhere),
        )
    }

    fn scene(session: &Session) -> &Scene {
        session.scene.as_ref().expect("the picture stands")
    }

    #[test]
    fn severing_a_connection_marks_it_in_the_picture_at_once() {
        let mut session = session();
        let rendered = scene(&session).edges[0].relation.clone();

        session.sever(&rendered);

        let marked = &scene(&session).edges[0];
        assert_eq!(marked.relation, rendered);
        assert_eq!(
            marked.status,
            EdgeStatus::Severed,
            "the picture shows what the plan says the moment the plan says it"
        );
    }

    #[test]
    fn planning_a_removal_marks_its_boxes_in_the_picture_at_once() {
        let mut session = session();

        session.plan_removal(&id("a"));

        assert_eq!(
            scene(&session).nodes.get(&id("a")),
            Some(&NodeStatus::Removed)
        );
    }

    #[test]
    fn a_plan_edit_hands_the_canvas_a_scene_of_its_own() {
        let mut session = session();
        let before = scene(&session).generation;

        session.plan_removal(&id("a"));

        assert!(
            scene(&session).generation > before,
            "a scene the canvas already routed must not pass for the new one"
        );
    }

    #[test]
    fn reading_the_picture_hands_the_canvas_the_scene_it_already_holds() {
        let mut session = session();
        let generation = scene(&session).generation;

        session.select(Some(Selection::Node(id("a"))));

        assert_eq!(
            scene(&session).generation,
            generation,
            "a selection asks a question about the picture; it does not rebuild it"
        );
    }

    /// Alpha read a type and a function, Beta a type.
    fn read_by_two() -> ArchitectureGraph {
        let mut graph = graph_of(&["a.src", "a.src#function:f"], &[], &[]);
        for (text, by) in [("a.src#type:A", "Alpha"), ("b.src#type:B", "Beta")] {
            graph
                .add_element(Element::declaration(
                    id(text),
                    ElementName::new("declared").unwrap(),
                    DeclarationKind::Type,
                    Some(AnalyzerName::new(by).unwrap()),
                ))
                .unwrap();
        }
        graph
    }

    #[test]
    fn a_gap_hides_while_its_analyzer_is_wholly_off_and_stands_otherwise() {
        let gaps = [
            unread_by("Alpha", "a.src", GapReason::NonUtf8Text),
            unread_by("Beta", "b.src", GapReason::NonUtf8Text),
        ];
        let board = Switchboard::of(&read_by_two());
        let alpha = AnalyzerName::new("Alpha").unwrap();
        let mut cut = Cut::whole();

        cut.set(
            cutaway_lenses::Switch {
                analyzer: alpha.clone(),
                kind: cutaway_lenses::ResultKind::Types,
            },
            cutaway_lenses::Setting::Off,
        );
        assert_eq!(
            declared(&gaps, &cut, &board).len(),
            2,
            "an analyzer partly on still has its reading in the picture"
        );

        cut.set_analyzer(&board, &alpha, cutaway_lenses::Setting::Off);
        assert_eq!(
            declared(&gaps, &cut, &board),
            [gaps[1].clone()],
            "nothing of a switched-off analyzer is in the picture, so nothing of it is missing"
        );
    }

    /// The root ⊃ {crates ⊃ app ⊃ main.rs ⊃ the type `App`, README.md}.
    fn repository() -> ArchitectureGraph {
        graph_of(
            &[
                ".",
                "crates",
                "crates/app",
                "crates/app/main.rs",
                "crates/app/main.rs#type:App",
                "README.md",
            ],
            &[
                (".", "crates"),
                (".", "README.md"),
                ("crates", "crates/app"),
                ("crates/app", "crates/app/main.rs"),
                ("crates/app/main.rs", "crates/app/main.rs#type:App"),
            ],
            &[],
        )
    }

    fn opened_on(graph: ArchitectureGraph) -> Session {
        Session::open(graph, Vec::new(), &Plan::new(), Box::new(Nowhere))
    }

    #[test]
    fn a_fresh_picture_stands_as_one_open_root_box() {
        let session = opened_on(repository());
        let view = &scene(&session).view;
        assert!(view.open.contains(&ElementId::root()));
        assert!(view.graph.element(&id("crates/app")).is_some());
        assert!(view.graph.element(&id("README.md")).is_some());
    }

    #[test]
    fn accepting_a_hit_on_a_folded_away_directory_selects_its_folded_box() {
        let mut session = opened_on(repository());
        let hit = cutaway_lenses::find(&session.viewed, "crates")
            .into_iter()
            .find(|hit| hit.id() == &id("crates"))
            .expect("the directory answers by its name");

        session.locate(&hit);

        assert_eq!(session.selection, Some(Selection::Node(id("crates/app"))));
    }

    #[test]
    fn accepting_a_hit_inside_closed_boxes_opens_the_picture_down_to_it() {
        let mut session = opened_on(repository());
        let hit = cutaway_lenses::find(&session.viewed, "App")
            .into_iter()
            .find(|hit| hit.id() == &id("crates/app/main.rs#type:App"))
            .expect("the type answers by its name");

        session.locate(&hit);

        assert_eq!(
            session.selection,
            Some(Selection::Node(id("crates/app/main.rs#type:App")))
        );
    }

    #[test]
    fn switching_a_kind_off_carries_the_selection_to_the_box_that_held_it() {
        let mut session = opened_on(repository());
        let hit = cutaway_lenses::find(&session.viewed, "App")
            .into_iter()
            .find(|hit| hit.id() == &id("crates/app/main.rs#type:App"))
            .unwrap();
        session.locate(&hit);

        session.flip(&switches::Flip::Kind(cutaway_lenses::ResultKind::Types));

        assert_eq!(
            session.selection,
            Some(Selection::Node(id("crates/app/main.rs"))),
            "the type rolled up into its file, and the question follows it there"
        );
    }

    /// What the picture writes beside the name of a box of the session's scene.
    fn aside_on(session: &Session, box_id: &str) -> Aside {
        let scene = scene(session);
        Labels::over(&scene.view.graph, &scene.containment, &session.renames)
            .counting(&session.counts)
            .label(&id(box_id))
            .aside
    }

    #[test]
    fn a_file_the_plan_adds_counts_in_its_closed_directory() {
        let mut session = session();
        assert_eq!(aside_on(&session, "a"), Aside::Count(FileCount(2)));
        session.addition.name = "three.rs".to_owned();

        session.add_element(&id("a"), PlannedKind::File);

        assert_eq!(session.addition.refused, None);
        assert_eq!(
            aside_on(&session, "a"),
            Aside::Count(FileCount(3)),
            "the planned file counts beside the two the sources hold"
        );
    }

    #[test]
    fn a_refused_addition_reads_beside_the_field_and_plans_nothing() {
        let mut session = opened_on(repository());
        session.addition.name = "nested.rs".to_owned();

        session.add_element(&id("README.md"), PlannedKind::File);

        assert!(
            session.addition.refused.is_some(),
            "a file holds no file, and the reader is told why"
        );
        assert!(session.plan.is_empty());
    }

    #[test]
    fn an_addition_inside_a_folded_box_lands_in_its_deepest_directory() {
        let mut session = opened_on(repository());
        session.addition.name = "lib.rs".to_owned();

        session.add_element(&id("crates/app"), PlannedKind::File);

        assert_eq!(session.addition.refused, None);
        assert!(session.viewed.element(&id("crates/app/lib.rs")).is_some());
    }

    #[test]
    fn a_dependency_on_the_directory_around_its_start_stands_in_the_picture() {
        let mut graph = graph_of(
            &[".", "app", "app/manifest.toml", "app/main.src", "README.md"],
            &[
                (".", "app"),
                (".", "README.md"),
                ("app", "app/manifest.toml"),
                ("app", "app/main.src"),
            ],
            &[],
        );
        graph
            .add_relation(depends("app/manifest.toml", "app"))
            .unwrap();
        let mut session = opened_on(graph);

        session.expand(&id("app"));

        assert!(
            scene(&session)
                .view
                .provenance
                .contains_key(&depends("app/manifest.toml", "app")),
            "the picture is laid out with the edge from the inner box to its frame"
        );
    }

    #[test]
    fn opening_a_box_leaves_its_corner_where_it_stood_on_the_screen() {
        let mut session = session();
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
}
