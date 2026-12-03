//! The boundary canvas: draws the laid-out view and reports what the user
//! clicked. All state changes happen in the app shell; the canvas only
//! renders, steers its camera, and hit-tests.
//!
//! The canvas maps world coordinates to the screen with its own pan/zoom
//! camera instead of egui's Scene. Scene scales already-rasterized glyphs,
//! which pixelates text; the camera instead picks the font size each frame,
//! so labels stay sharp at every magnification.

use std::collections::BTreeMap;
use std::sync::Arc;

use cutaway_architecture::{ArchitectureGraph, Element, ElementId, ElementKind, Relation};
use eframe::egui::emath::TSTransform;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::bundle::{self, Bundle};
use crate::camera::{self, Camera};
use crate::focus::{Direction, Focus, Strength};
use crate::glyph;
use crate::label::{Label, Labels, MarkTag, Renames};
use crate::layout::{FileCounts, HEADER, Layout};
use crate::minimap::{Minimap, Outline};
use crate::routing::{self, Path, Route, Scope};
use crate::summary::{Block, Summary, summarize};

/// How one dependency edge is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeStatus {
    /// Part of the current architecture: monochrome, solid.
    Existing,
    /// Every concrete dependency behind it is planned for removal: red,
    /// dashed.
    Severed,
    /// Some but not all concrete dependencies behind it are planned for
    /// removal: the normal stroke - most of the connection stays - with a
    /// red mark beside the arrowhead saying the plan has touched it.
    PartiallySevered { severed: usize, total: usize },
    /// Planned addition: green, dashed.
    Drawn,
}

#[derive(Debug, Clone)]
pub struct EdgeVisual {
    pub relation: Relation,
    pub status: EdgeStatus,
    pub annotated: bool,
    /// How many concrete dependencies this one edge stands for. A heavier
    /// edge draws thicker, so the picture says where the traffic is.
    pub weight: usize,
}

/// What the plan does to one box the picture draws. A box no [`Content`]
/// names stands as the architecture has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeStatus {
    /// The element itself, or a boundary that holds it, is planned for
    /// removal: red, exactly as a severed connection reads.
    Removed,
    /// The element exists only in the plan: green, exactly as a drawn
    /// connection reads.
    Added,
    /// The element stays where it is and changes: renamed, split, merged
    /// into another, or reworked. Amber, because neither what is going nor
    /// what is arriving describes it.
    Modified,
}

/// What the user clicked on the canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanvasAction {
    Node(ElementId),
    /// A double-clicked boundary: the reader asks to see inside it.
    Expand(ElementId),
    Edge(Relation),
    Background,
}

/// One frame's input to the canvas.
pub struct Content<'a> {
    /// Which rebuild produced this picture. Everything the canvas keeps
    /// between frames answers for one generation and is computed again once
    /// a new one arrives.
    pub generation: u64,
    pub view: &'a ArchitectureGraph,
    pub layout: &'a Layout,
    /// The rectangle the whole picture occupies in world coordinates.
    pub world: Rect,
    pub edges: &'a [EdgeVisual],
    /// The boxes the plan has touched. Everything else stands as it is.
    pub nodes: &'a BTreeMap<ElementId, NodeStatus>,
    /// The new names the plan gives boxes, so a renamed one says what it
    /// becomes.
    pub renames: &'a Renames,
    /// The files beneath every box of the view, which a closed directory
    /// writes beside its name.
    pub counts: &'a FileCounts,
    pub selected_edge: Option<&'a Relation>,
    pub selected_node: Option<&'a ElementId>,
    /// What the selection puts in focus; None while nothing is selected,
    /// and then nothing fades.
    pub focus: Option<&'a Focus>,
    /// The boxes the corner map draws.
    pub outline: &'a Outline,
    pub draw_source: Option<&'a ElementId>,
}

/// The three colours the plan speaks in: what is going, what is arriving,
/// and what stays and changes. They carry the same weight on a dark canvas,
/// so no mark shouts over the others and the picture reads as one plan.
pub const SEVERED: Color32 = Color32::from_rgb(205, 70, 60);
pub const DRAWN: Color32 = Color32::from_rgb(70, 165, 80);
pub const MODIFIED: Color32 = Color32::from_rgb(214, 162, 48);

/// The two colours a selection speaks in: what the selected boundary depends
/// on, and what depends on it. A selection asks both questions at once, and
/// a single ink for both leaves the reader counting arrowheads to tell the
/// answers apart. Cyan and magenta are the two hues the plan's red, green
/// and amber leave free - orange would sit beside both the amber and the
/// red - so a lit connection never reads as a planned one. Both run bright:
/// they carry the answer the reader asked for and paint over the picture to
/// give it.
pub const DEPENDENCY: Color32 = Color32::from_rgb(60, 190, 215);
pub const DEPENDENT: Color32 = Color32::from_rgb(225, 105, 195);

/// The size a label paints at while the camera stands at 1:1.
pub(crate) const LABEL_SIZE: f32 = 13.0;
/// The smallest font that still reads: below this a label paints texture
/// instead of a name, so it paints nothing at all.
pub(crate) const LEGIBLE_FONT: f32 = 4.0;
/// Where a box's name starts, measured from the box's top left corner while
/// the camera stands at 1:1. A row of mark labels keeps the same distance
/// from the box's right edge.
pub(crate) const NAME_INSET: Vec2 = Vec2::new(10.0, 6.0);
/// The size a mark label paints at while the camera stands at 1:1: far
/// under the name beside it, so the label reads as a remark about the box
/// and never as its name, and it stops reading before the name does as the
/// camera pulls back.
pub(crate) const MARK_SIZE: f32 = 8.0;
/// The size a closed directory's file count paints at while the camera
/// stands at 1:1: the size of a mark label, because the count too is a
/// remark about the box beside its name.
pub(crate) const FILE_COUNT_SIZE: f32 = MARK_SIZE;
/// The space a closed directory keeps free between its name and its file
/// count, while the camera stands at 1:1.
pub(crate) const FILE_COUNT_CLEARANCE: f32 = 8.0;
/// The space between two mark labels of one row, at [`MARK_SIZE`].
pub(crate) const MARK_SPACING: f32 = 6.0;
/// The space a box keeps free between its name and the row of its mark
/// labels, while the camera stands at 1:1.
pub(crate) const MARK_CLEARANCE: f32 = 12.0;
/// The thinnest a stroke ever draws, however far the camera pulls back.
pub(crate) const HAIRLINE: f32 = 0.75;
/// Screen-pixel distance within which a pointer catches an edge.
const EDGE_REACH: f32 = 8.0;
/// Straight segments each cubic of a route flattens into for drawing and
/// hit-testing.
const CURVE_SEGMENTS: u16 = 24;
/// Color strength left to everything outside the selection's neighborhood.
const FADE: f32 = 0.18;
/// Color strength left to the frames around the selection's neighborhood:
/// enough to read their names, little enough to stay background.
const CONTEXT: f32 = 0.55;
/// Color strength of a frame's border: the frame is the room its parts sit
/// in, so its outline stays a step behind the name it carries.
const FRAME_BORDER: f32 = 0.6;
/// Color strength of a kind glyph beside the name it marks.
const GLYPH: f32 = 0.55;
/// Color strength of a closed directory's file count beside its name: a
/// remark about the box, a step behind the name.
const FILE_COUNT_INK: f32 = 0.5;
/// Color strength of the border of a file or a declaration box.
const LEAF_BORDER: f32 = 0.8;
/// The most of its ink a plain file chip's border keeps at rest, before
/// the leaf border's own step: a file is drawn quieter than a directory, so
/// the directories carry the outline of the picture.
const CHIP_BORDER: f32 = 0.45;
/// The most of its ink a plain file chip's name and glyph keep at rest.
const CHIP_NAME: f32 = 0.75;
/// How far a file chip's fill steps from the frame it stands in toward the
/// fill of a solid box: enough to lift the chip off the frame, little
/// enough that it reads as part of it.
const CHIP_FILL: f32 = 0.35;
/// The gap between a kind glyph and its name, in font sizes.
const GLYPH_GAP: f32 = 0.3;
/// How far a frame's interior steps from the backdrop toward the tint of its
/// nesting level.
const WASH: f32 = 0.06;
/// Stroke width of an edge that stands for a single concrete dependency.
const EDGE_WIDTH: f32 = 1.2;
/// Width added per square root of the further concrete dependencies a
/// rolled-up edge stands for.
const WEIGHT_WIDTH: f32 = 0.7;
/// The widest an edge draws, however much it stands for: past this the
/// stroke stops reading as a line and starts hiding the boxes.
const MAX_EDGE_WIDTH: f32 = 4.0;
/// Width added while the pointer catches an edge.
const HOVER_WIDTH: f32 = 0.7;
/// Width added while an edge is selected.
const SELECTED_WIDTH: f32 = 1.5;
/// The dash and the gap of a planned or compared stroke, in world units:
/// they scale with the camera like the rest of the picture.
const DASH: f32 = 8.0;
const DASH_GAP: f32 = 5.0;
/// The smallest magnification the dash pattern shrinks to. Further out the
/// pattern keeps its size on screen, so a dashed stroke never thins into a
/// stipple that reads as a solid one.
const DASH_FLOOR: f32 = 0.5;
/// Width and color strength left to an edge that stays inside one top-level
/// boundary: a boundary's internal wiring is not the picture's subject, and
/// a dense boundary would otherwise drown the crossings around it.
const INTRA_WIDTH: f32 = 0.75;
const INTRA: f32 = 0.6;
/// How many edges must share one side before their ink is at its calmest. A
/// popular file receives fifteen to twenty arrows; past that the picture
/// says "many", and the count itself is the panel's answer, not the paint's.
const CROWD_FULL: f32 = 16.0;
/// The ink a stroke keeps in a full crowd: enough to follow one stroke with
/// the eye, little enough that twenty arrivals read as a calm mass instead
/// of a thicket over the box they reach. A stroke that runs alone keeps all
/// of its ink.
const CROWD_INK: f32 = 0.45;
/// Color strength of a summary block's fill: far past the wash of a frame
/// that shows its parts, so a block reads as the one solid thing it is.
const BLOCK: f32 = 0.22;
/// The size of a block's count line, in shares of the name above it.
const COUNT_SIZE: f32 = 0.8;
/// The margin a summary block keeps around its text.
const BLOCK_MARGIN: f32 = 6.0;
/// Opacity of the minimap's own background: enough to lift the map off the
/// picture, little enough to read the picture through it. The map is the one
/// surface whose translucency carries meaning - it lies over the whole
/// picture and must let it through - so it stays alpha-based while the
/// picture itself paints flat.
const MAP_FILL: f32 = 0.85;
/// Color strength of the map's frame, of the fill of the boxes on it, and
/// of their outline. The map is chrome about the picture, so it stays under
/// everything the picture itself draws. All three lie on the map's own
/// translucent surface rather than on the backdrop, so they thin their alpha
/// along with it.
const MAP_BORDER: f32 = 0.3;
const MAP_BOX_FILL: f32 = 0.14;
const MAP_BOX_BORDER: f32 = 0.45;
/// Width of the rectangle that marks where the reader stands on the map.
const HERE_WIDTH: f32 = 1.5;
/// How far past its own box a mark of the picture may still put ink, in
/// screen pixels. A border straddles the box edge, an arrowhead spreads
/// across the line it ends, and the dot of a severed connection sits on the
/// line: at the closest the camera ever comes, the widest of them reaches a
/// little over twenty pixels out. Everything that decides whether a mark is
/// worth building gives it this much room, so nothing is dropped that the
/// reader would have seen a sliver of.
const OVERHANG: f32 = 32.0;

pub fn show(
    ui: &mut Ui,
    content: &Content<'_>,
    camera: &mut Camera,
    strokes: &mut Strokes,
) -> Option<CanvasAction> {
    let viewport = ui.max_rect();
    let world = content.world;

    // The background sits below every node, so nodes win overlapping hits.
    let background = ui.interact(
        viewport,
        ui.id().with("canvas-background"),
        Sense::click_and_drag(),
    );
    // The map paints and answers the pointer in a layer of its own above the
    // picture, so a click on it reaches neither the boxes nor the background
    // beneath it. Travel lands here, before anything else this frame reads
    // the camera.
    let (camera, map, landing) = {
        let mut current = camera.advance(ui, world, viewport);
        current = camera::steer(ui, &background, viewport, world, camera, current);
        let map = Minimap::of(world, viewport, current);
        if let Some(map) = &map
            && let Some(travelled) = travel(ui, map, content.outline, viewport, current)
        {
            // A grip on the map is the reader's hand on the picture: it
            // must answer under the finger, never travel behind it.
            current = camera.hold(travelled);
        }
        let landing = camera.bound_for().unwrap_or(current);
        (current, map, landing)
    };

    // What the magnification has shrunk past reading decides before anything
    // paints, hit-tests, or routes: the picture that follows is the one that
    // stands, boxes and edges alike. Nothing of it follows the pointer, so
    // it is decided again only where the scene or the magnification moved.
    // A camera in flight passes through magnifications it never rests at,
    // so the picture it shows on the way is the one it lands on.
    strokes.refresh(
        content,
        Vantage {
            scene: content.generation,
            zoom: landing.scaling,
        },
    );
    strokes.project(camera, viewport);
    let touched = interact_nodes(ui, &strokes.targets, camera, viewport);
    let hovered_node = touched.hovered;

    // The map is opaque to the picture beneath it: an edge that runs under
    // the map is not the edge the reader points at.
    let pointer = ui
        .input(|input| input.pointer.hover_pos())
        .filter(|position| viewport.contains(*position))
        .filter(|position| !map.as_ref().is_some_and(|map| map.rect.contains(*position)));
    let hovered_edge = match &hovered_node {
        Some(_) => None,
        None => pointer.and_then(|position| nearest_curve(&strokes.drawn, position, camera)),
    };
    // One reading of the labels answers the whole frame: the tooltip over a
    // stroke and every box of the picture name the same boundaries.
    let labels = Labels::renaming(content.view, content.renames).counting(content.counts);
    if let Some(index) = hovered_edge {
        ui.ctx()
            .output_mut(|output| output.cursor_icon = CursorIcon::PointingHand);
        describe_edge(ui, content, &labels, &strokes.drawn[index].bundle);
    }

    let visuals = ui.visuals();
    let surface = Paint {
        painter: ui.painter().with_clip_rect(viewport),
        camera,
        viewport,
        background: visuals.panel_fill,
        base: visuals.text_color(),
        fill: visuals.extreme_bg_color,
        washes: washes(visuals),
        labels,
        focus: content.focus,
    };
    paint(
        &surface,
        content,
        strokes,
        &Pointed {
            node: hovered_node.as_ref(),
            edge: hovered_edge,
        },
    );

    // A double click also reports as a click, and its first click already
    // selected the node; the deeper answer is the one that stands.
    if let Some(id) = touched.double_clicked {
        return Some(CanvasAction::Expand(id));
    }
    if let Some(id) = touched.clicked {
        return Some(CanvasAction::Node(id));
    }
    if background.clicked() {
        return background
            .interact_pointer_pos()
            .and_then(|position| nearest_curve(&strokes.drawn, position, camera))
            .map(|index| {
                CanvasAction::Edge(
                    content.edges[strokes.drawn[index].bundle.lead]
                        .relation
                        .clone(),
                )
            })
            .or(Some(CanvasAction::Background));
    }
    None
}

/// What a set of routed strokes answers for: the scene that laid the boxes
/// out, and the magnification the summary decided against.
///
/// Neither the pointer nor the selection appears here, because neither
/// changes where a stroke runs: they change only how strongly it paints.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vantage {
    scene: u64,
    zoom: f32,
}

/// The strokes of the picture, kept between frames.
///
/// Deciding what the magnification blurs, gathering the edges into strokes
/// and routing them around the boxes is the most expensive work the canvas
/// does, and none of it follows the reader's hand. A frame that changed
/// neither the scene nor the magnification therefore draws the strokes it
/// drew last time; a frame that only moved the camera flattens nothing anew
/// and merely places the lines it already holds in front of it.
#[derive(Default)]
pub struct Strokes {
    /// What the held strokes answer for; None until the first frame routes
    /// them.
    vantage: Option<Vantage>,
    summary: Summary,
    /// What the pointer can touch under the summary, in the order the areas
    /// register.
    targets: Vec<(ElementId, Rect)>,
    drawn: Vec<DrawnEdge>,
    /// The strokes in front of the camera of the current frame, by their
    /// place in `drawn`, ascending. Only these carry a screen line.
    shown: Vec<usize>,
}

impl Strokes {
    /// Brings the strokes up to date for one scene at one magnification.
    ///
    /// The summary answers to both, so a turn of the wheel decides it anew.
    /// The strokes answer to the scene and to what the summary blurs alone:
    /// pulling back a little changes the magnification without changing what
    /// stands for what, and then nothing is bundled or routed again.
    fn refresh(&mut self, content: &Content<'_>, vantage: Vantage) {
        if self.vantage == Some(vantage) {
            return;
        }
        let same_scene = self.vantage.is_some_and(|held| held.scene == vantage.scene);
        self.vantage = Some(vantage);
        let summary = summarize(content.view, content.layout, vantage.zoom);
        let stands = same_scene && summary.stands_for() == self.summary.stands_for();
        self.summary = summary;
        if stands {
            return;
        }
        // Every block stands for at least one child of its frame, so a
        // summary that stands for the same elements draws the same blocks,
        // and the pointer finds the same boxes.
        self.targets = targets(content.layout, &self.summary)
            .into_iter()
            .map(|(id, rect)| (id.clone(), rect))
            .collect();
        // The edges gather into strokes before anything is routed: the
        // routing spreads one anchor per edge along a side, so a pile the
        // picture draws as one line must arrive there as one line.
        let bundles = bundle::bundles(content.edges, self.summary.stands_for());
        let routes = routing::routes(
            content.view,
            content.layout,
            self.summary.stands_for(),
            bundles
                .iter()
                .map(|stroke| &content.edges[stroke.lead].relation),
        );
        self.drawn = bundles
            .into_iter()
            .zip(routes)
            .map(|(bundle, route)| DrawnEdge {
                curve: route.as_ref().map(|route| Curve::of(&route.path)),
                route,
                bundle,
                screen: Vec::new(),
            })
            .collect();
    }

    /// Places the flattened lines that reach the viewport in front of the
    /// camera, writing into the buffers of the last frame. The camera moves
    /// every frame and the lines themselves do not, so the run is a scale and
    /// a shift per point and nothing is allocated after the first frame of a
    /// set of strokes.
    ///
    /// A stroke whose box misses the viewport, [`OVERHANG`] included, keeps
    /// an empty line: it paints nothing, and the pointer, which stands
    /// inside the viewport, is further than [`EDGE_REACH`] from all of it.
    fn project(&mut self, camera: TSTransform, viewport: Rect) {
        self.shown.clear();
        for (index, stroke) in self.drawn.iter_mut().enumerate() {
            stroke.screen.clear();
            let Some(curve) = &stroke.curve else {
                continue;
            };
            if !on_screen(camera.mul_rect(curve.bounds), viewport) {
                continue;
            }
            stroke
                .screen
                .extend(curve.points.iter().map(|point| camera.mul_pos(*point)));
            self.shown.push(index);
        }
    }
}

/// One stroke of the picture: the edges it draws, where it runs, the line it
/// flattens to in world coordinates, and that same line in front of the
/// camera of the current frame.
struct DrawnEdge {
    bundle: Bundle,
    route: Option<Route>,
    curve: Option<Curve>,
    /// The world line placed on the screen. Empty while the stroke has no
    /// route to draw.
    screen: Vec<Pos2>,
}

/// One run flattened to a polyline in world coordinates, with the box it
/// occupies. The box answers the pointer before the points do: a stroke
/// whose box the pointer misses cannot be the stroke the pointer catches.
struct Curve {
    points: Vec<Pos2>,
    bounds: Rect,
}

impl Curve {
    fn of(path: &Path) -> Self {
        let points = path.points(CURVE_SEGMENTS);
        let bounds = Rect::from_points(&points);
        Self { points, bounds }
    }
}

/// Names the stroke under the pointer: which boundaries it joins, how many
/// concrete dependencies it stands for, and what the plan does to it. A
/// stroke that draws several connections names the pair of boxes it runs
/// between and the one connection a click on it selects. The canvas
/// hit-tests its own edges, so the tooltip follows the pointer instead of a
/// widget.
fn describe_edge(ui: &Ui, content: &Content<'_>, labels: &Labels<'_>, bundle: &Bundle) {
    let Some(lead) = content.edges.get(bundle.lead) else {
        return;
    };
    let joins = format!(
        "{} {} {}",
        labels.qualified(&lead.relation.from),
        glyph::OUTWARD,
        labels.qualified(&lead.relation.to)
    );
    let heading = if bundle.merged() {
        format!(
            "{} connections between {} and {}",
            bundle.members.len(),
            labels.qualified(&bundle.from),
            labels.qualified(&bundle.to)
        )
    } else {
        joins.clone()
    };
    let selects = bundle
        .merged()
        .then(|| format!("Click selects the heaviest: {joins}"));
    // A planned addition stands for nothing concrete yet, so it counts
    // nothing; every edge the architecture already carries does.
    let stands_for = match (lead.status, bundle.weight) {
        (EdgeStatus::Drawn, _) => None,
        (_, 1) => Some("1 concrete dependency".to_owned()),
        (_, many) => Some(format!("{many} concrete dependencies")),
    };
    egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        ui.id().with("edge-tooltip"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        ui.label(heading);
        if let Some(stands_for) = stands_for {
            ui.label(stands_for);
        }
        if let Some(selects) = selects {
            ui.label(selects);
        }
        match lead.status {
            EdgeStatus::Existing => {}
            EdgeStatus::Severed => {
                ui.colored_label(SEVERED, "Planned for removal.");
            }
            EdgeStatus::PartiallySevered { severed, total } => {
                ui.colored_label(
                    SEVERED,
                    format!("{severed} of {total} concrete dependencies severed."),
                );
            }
            EdgeStatus::Drawn => {
                ui.colored_label(DRAWN, "Planned addition.");
            }
        }
    });
}

/// Paints the corner overview and answers the pointer on it: a click or a
/// drag anywhere on the map travels there, and the marked rectangle follows
/// the pointer as a scrollbar thumb does. Returns the camera the map asks
/// for, and None while nobody points at it.
///
/// The map lives in a layer above the picture, so its area takes the click
/// before the boxes and the background under it ever see it.
fn travel(
    ui: &Ui,
    map: &Minimap,
    outline: &Outline,
    viewport: Rect,
    camera: TSTransform,
) -> Option<TSTransform> {
    let mut travelled = None;
    egui::Area::new(ui.id().with("minimap"))
        .order(egui::Order::Middle)
        .fixed_pos(map.rect.min)
        .show(ui.ctx(), |ui| {
            let response = ui.allocate_rect(map.rect, Sense::click_and_drag());
            if let Some(pointer) = response.interact_pointer_pos() {
                travelled = Some(map.travel(pointer, viewport, camera));
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            paint_map(ui, map, outline, viewport, travelled.unwrap_or(camera));
        });
    travelled
}

/// Draws the world at map scale: the outer boxes as plain outlines, no
/// edges and no names. At this size a name is a smudge and an edge is a
/// scribble; the shape of the picture and the place the reader stands in it
/// are the whole message.
fn paint_map(ui: &Ui, map: &Minimap, outline: &Outline, viewport: Rect, camera: TSTransform) {
    let visuals = ui.visuals();
    let ink = visuals.text_color();
    let painter = ui.painter();
    painter.rect(
        map.rect,
        CornerRadius::same(4),
        visuals.panel_fill.gamma_multiply(MAP_FILL),
        Stroke::new(1.0, ink.gamma_multiply(MAP_BORDER)),
        StrokeKind::Middle,
    );
    for boundary in map.boxes(outline) {
        painter.rect(
            boundary,
            CornerRadius::ZERO,
            ink.gamma_multiply(MAP_BOX_FILL),
            Stroke::new(HAIRLINE, ink.gamma_multiply(MAP_BOX_BORDER)),
            StrokeKind::Middle,
        );
    }
    painter.rect_stroke(
        map.looked_at(viewport, camera),
        CornerRadius::ZERO,
        Stroke::new(HERE_WIDTH, visuals.selection.stroke.color),
        StrokeKind::Middle,
    );
}

/// What the pointer did to the nodes this frame.
struct Touched {
    hovered: Option<ElementId>,
    clicked: Option<ElementId>,
    double_clicked: Option<ElementId>,
}

/// Registers a click-and-hover area for every node the picture paints. The
/// nodes register after the background, so a click that lands on a node
/// never reaches the background - which is what keeps a double-clicked node
/// out of the background's refit.
fn interact_nodes(
    ui: &mut Ui,
    targets: &[(ElementId, Rect)],
    camera: TSTransform,
    viewport: Rect,
) -> Touched {
    let mut touched = Touched {
        hovered: None,
        clicked: None,
        double_clicked: None,
    };
    for (id, rect) in targets {
        let on_screen = camera.mul_rect(*rect).intersect(viewport);
        if !on_screen.is_positive() {
            continue;
        }
        let response = ui
            .interact(on_screen, ui.id().with(id.as_str()), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.hovered() {
            touched.hovered = Some(id.clone());
        }
        if response.clicked() {
            touched.clicked = Some(id.clone());
        }
        if response.double_clicked() {
            touched.double_clicked = Some(id.clone());
        }
    }
    touched
}

/// What the pointer can touch, in the order the areas register: containers
/// first, so a leaf inside one wins the overlapping hit. A container answers
/// on its header strip alone, because its interior belongs to its children;
/// a summary block has no interior to give away, so it answers over its
/// whole box, exactly as a leaf does. Nothing a block stands for offers the
/// pointer anything at all.
fn targets<'a>(layout: &'a Layout, summary: &Summary) -> Vec<(&'a ElementId, Rect)> {
    let mut targets: Vec<(&ElementId, Rect)> = layout
        .containers
        .iter()
        .filter(|frame| !summary.hides(&frame.id))
        .map(|frame| {
            let rect = layout.rects[&frame.id];
            let touchable = match summary.block(&frame.id) {
                Some(_) => rect,
                None => header_of(rect),
            };
            (&frame.id, touchable)
        })
        .collect();
    targets.extend(
        layout
            .leaves
            .iter()
            .map(|leaf| &leaf.id)
            .filter(|id| !summary.hides(id))
            .map(|id| (id, layout.rects[id])),
    );
    targets
}

/// The clickable strip along a container's top edge.
fn header_of(rect: Rect) -> Rect {
    Rect::from_min_size(rect.min, vec2(rect.width(), HEADER))
}

struct Paint<'a> {
    painter: egui::Painter,
    camera: TSTransform,
    /// The screen rectangle the picture paints into. A mark that misses it
    /// costs the same to build as one the reader sees, so it is never built.
    viewport: Rect,
    /// The surface the whole picture lies on. Every weakened mark blends
    /// against it instead of thinning its own alpha, so no two weakened
    /// marks can stack into a stronger one.
    background: Color32,
    base: Color32,
    fill: Color32,
    /// The inks frames tint their interiors with, by nesting depth parity.
    washes: [Color32; 2],
    labels: Labels<'a>,
    focus: Option<&'a Focus>,
}

impl Paint<'_> {
    /// The label font at the current zoom; None when too small to read.
    fn font(&self) -> Option<FontId> {
        legible(LABEL_SIZE * self.camera.scaling)
    }

    /// The mark label font at the current zoom; None when too small to read.
    fn mark_font(&self) -> Option<FontId> {
        legible(MARK_SIZE * self.camera.scaling)
    }

    fn stroke_width(&self, width: f32) -> f32 {
        (width * self.camera.scaling).max(HAIRLINE)
    }

    fn element(&self, id: &ElementId) -> Strength {
        self.focus
            .as_ref()
            .map_or(Strength::Focused, |focus| focus.element(id))
    }

    /// Which way this edge runs about the selection. Nothing selected is
    /// nothing asked, so no edge runs any way at all.
    fn direction(&self, relation: &Relation) -> Option<Direction> {
        self.focus
            .as_ref()
            .and_then(|focus| focus.direction(relation))
    }

    fn tones(&self) -> Tones {
        Tones {
            background: self.background,
            fill: self.fill,
            washes: self.washes,
        }
    }
}

/// A font of this screen size; None where the size is too small to read.
fn legible(size: f32) -> Option<FontId> {
    (size >= LEGIBLE_FONT).then(|| FontId::proportional(size))
}

/// The tints that separate one nesting level from the next: consecutive
/// depths wash in opposite directions, one toward the text and one toward
/// the deepest background, so no frame shares the shade of the frame around
/// it. Both directions come from the theme, so a light and a dark canvas
/// read alike. Each frame steps only [`WASH`] of the way toward its tint,
/// which leaves the boxes and the edges the picture.
fn washes(visuals: &egui::Visuals) -> [Color32; 2] {
    [visuals.text_color(), visuals.extreme_bg_color]
}

/// A flat step from the backdrop toward an ink: each channel moves `share`
/// of the way, and the answer is opaque.
///
/// This is what weakening a mark means on this canvas. Weakening by alpha
/// instead lets marks composite: two faded strokes crossing on a dark
/// backdrop add their ink and read brighter than either, which is exactly
/// the shout the fade exists to prevent. A flat step answers one color per
/// (backdrop, ink, share), so a hundred faded strokes over one another read
/// as one.
///
/// Blending the same backdrop twice is the same as blending once with the
/// product of the shares, so callers that weaken for several reasons
/// multiply the shares and step once - one rounding, one answer.
fn toward(background: Color32, ink: Color32, share: f32) -> Color32 {
    // A share outside the range names no color between the two ends, so it
    // holds at the end it passed.
    let share = share.clamp(0.0, 1.0);
    // Both ends enter opaque, which is what makes the step a step between
    // two colors rather than a lerp of two coverages.
    let opaque = |color: Color32| Color32::from_rgb(color.r(), color.g(), color.b());
    opaque(background).lerp_to_gamma(opaque(ink), share)
}

/// How much of its ink a mark keeps at each strength.
fn share_of(strength: Strength) -> f32 {
    match strength {
        Strength::Focused => 1.0,
        Strength::Context => CONTEXT,
        Strength::Faded => FADE,
    }
}

/// The ink a box draws its border and its name in: the plan's colour where
/// the plan has touched the box, the picture's own ink everywhere else. The
/// plan speaks before the focus dims, so a marked box still fades into the
/// background when the reader asks about something else.
fn node_ink(base: Color32, status: Option<&NodeStatus>) -> Color32 {
    match status {
        None => base,
        Some(NodeStatus::Removed) => SEVERED,
        Some(NodeStatus::Added) => DRAWN,
        Some(NodeStatus::Modified) => MODIFIED,
    }
}

/// The color a mark paints in at a given strength: the ink itself in focus,
/// and a flat step from the backdrop toward it everywhere else.
fn shade(background: Color32, ink: Color32, strength: Strength) -> Color32 {
    toward(background, ink, share_of(strength))
}

/// The ink a stroke draws its line, its arrowhead and its annotation mark
/// in.
///
/// The plan speaks first: a connection it removes or adds is going or
/// arriving whatever the reader asks about. Everything the architecture
/// carries answers the selection instead, one colour per question - what the
/// selection depends on, what depends on the selection - so the two answers
/// never have to be told apart by following an arrow to its head. A
/// connection with both ends inside the selection answers neither question
/// and keeps the picture's own ink, as does every connection while nothing
/// is selected.
fn edge_ink(base: Color32, status: EdgeStatus, direction: Option<Direction>) -> Color32 {
    match status {
        EdgeStatus::Severed => SEVERED,
        EdgeStatus::Drawn => DRAWN,
        // A partly severed connection mostly stays, so it reads as the
        // connection it is; the red mark by its arrowhead carries the plan's
        // part of the story.
        EdgeStatus::Existing | EdgeStatus::PartiallySevered { .. } => match direction {
            Some(Direction::Outgoing) => DEPENDENCY,
            Some(Direction::Incoming) => DEPENDENT,
            Some(Direction::Internal) | None => base,
        },
    }
}

/// The one way a stroke runs about the selection, out of the ways the edges
/// it draws run. A stroke is a single line and carries a single answer, so
/// edges that disagree - and a stroke the selection says nothing about -
/// leave it without a direction.
fn agreed(directions: impl IntoIterator<Item = Option<Direction>>) -> Option<Direction> {
    let mut agreed: Option<Direction> = None;
    for direction in directions.into_iter().flatten() {
        match agreed {
            None => agreed = Some(direction),
            Some(first) if first == direction => {}
            Some(_) => return None,
        }
    }
    agreed
}

/// How each stroke in front of the camera paints this frame: how strongly,
/// and whether it paints over the boxes or under them. Both answers come
/// from one walk over the strokes the frame shows, in the order of
/// [`Strokes::shown`], and both passes of the painting read them.
struct Emphasis {
    strengths: Vec<Strength>,
    lifted: Vec<bool>,
}

impl Emphasis {
    fn of(
        focus: Option<&Focus>,
        content: &Content<'_>,
        strokes: &Strokes,
        hovered: Option<usize>,
    ) -> Emphasis {
        let strengths: Vec<Strength> = strokes
            .shown
            .iter()
            .map(|index| {
                strokes.drawn[*index].bundle.strength(|edge| {
                    focus.map_or(Strength::Focused, |focus| {
                        focus.edge(&content.edges[edge].relation)
                    })
                })
            })
            .collect();
        let hovered = hovered.and_then(|index| strokes.shown.binary_search(&index).ok());
        let lifted = lifted(&strengths, hovered, focus.is_some());
        Emphasis { strengths, lifted }
    }
}

/// Which strokes paint after the boxes instead of before them.
///
/// The strokes a selection lights are the answer the reader asked for, and
/// an answer painted under the boxes and among the faded strokes is one the
/// reader has to dig out: a leaf covers it, and any dim stroke drawn later
/// crosses over it. So the lit strokes - and the one the pointer holds -
/// paint last, over everything. With nothing selected there is no answer to
/// lift and every stroke paints in one pass, under the boxes it runs between.
fn lifted(strengths: &[Strength], hovered: Option<usize>, selected: bool) -> Vec<bool> {
    strengths
        .iter()
        .enumerate()
        .map(|(index, strength)| {
            selected && (*strength == Strength::Focused || hovered == Some(index))
        })
        .collect()
}

/// What the pointer holds this frame: at most one box, or at most one
/// stroke. A box under the pointer takes it, so the two never answer at
/// once. A stroke from a box to the frame around it obeys the same rule:
/// where it passes under a leaf or a header strip the box answers, and the
/// frame's interior, which no box claims, carries its arrowhead, so the
/// pointer always finds the stroke there.
struct Pointed<'a> {
    node: Option<&'a ElementId>,
    edge: Option<usize>,
}

fn paint(paint: &Paint<'_>, content: &Content<'_>, strokes: &Strokes, pointed: &Pointed<'_>) {
    let emphasis = Emphasis::of(paint.focus, content, strokes, pointed.edge);
    paint_containers(paint, content, &strokes.summary, pointed.node);
    paint_edges(paint, content, strokes, pointed, &emphasis, false);
    paint_leaves(paint, content, &strokes.summary, pointed.node);
    paint_edges(paint, content, strokes, pointed, &emphasis, true);
}

/// Whether a mark that occupies this screen rectangle reaches the canvas at
/// all. A mark entirely beside the viewport paints nothing a reader can see,
/// and building its shapes costs exactly as much as building a visible one.
///
/// The rectangle is the mark's own box; the border, the arrowhead and the
/// dots a mark carries reach a little past it, so the test gives every mark
/// [`OVERHANG`] of slack and never drops one that grazes the edge.
fn on_screen(mark: Rect, viewport: Rect) -> bool {
    mark.expand(OVERHANG).intersects(viewport)
}

fn paint_containers(
    paint: &Paint<'_>,
    content: &Content<'_>,
    summary: &Summary,
    hovered: Option<&ElementId>,
) {
    for frame in &content.layout.containers {
        let id = &frame.id;
        if summary.hides(id) {
            continue;
        }
        let rect = paint.camera.mul_rect(content.layout.rects[id]);
        if !on_screen(rect, paint.viewport) {
            continue;
        }
        let block = summary.block(id);
        // A block is the only mark its contents have left, so it paints as
        // strongly as the strongest thing it stands for.
        let strength = match block {
            Some(block) => block.strength(|inside| paint.element(inside)),
            None => paint.element(id),
        };
        let attention = Attention::of(content, id, hovered);
        let ink = node_ink(paint.base, content.nodes.get(id));
        let frame_look = frame_look(&paint.tones(), frame.depth, ink, strength);
        if let Some(block) = block {
            let look = BoxLook {
                fill: toward(paint.background, paint.base, BLOCK * share_of(strength)),
                ..frame_look
            };
            paint_box(paint, rect, &look, attention);
            paint_block_text(paint, rect, id, block, strength, ink);
            continue;
        }
        paint_box(paint, rect, &frame_look, attention);
        let label = paint.labels.label(id);
        if let Some(name) = paint_frame_name(paint, rect, &label, &frame_look) {
            paint_marks_beside(paint, rect, name, &label.marks, strength);
        }
    }
}

/// How the reader's pointer and selection single out one box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Attention {
    /// The box is selected, or a connection being drawn starts from it.
    selected: bool,
    hovered: bool,
}

impl Attention {
    const RESTING: Self = Self {
        selected: false,
        hovered: false,
    };

    fn of(content: &Content<'_>, id: &ElementId, hovered: Option<&ElementId>) -> Self {
        Self {
            selected: content.selected_node == Some(id) || content.draw_source == Some(id),
            hovered: hovered == Some(id),
        }
    }

    /// The width of the box's border while the camera stands at 1:1.
    fn width(self) -> f32 {
        if self.selected {
            2.5
        } else if self.hovered {
            1.8
        } else {
            1.0
        }
    }
}

/// The colours of the theme every box blends between.
struct Tones {
    /// The surface the whole picture lies on.
    background: Color32,
    /// The ink a solid box fills toward.
    fill: Color32,
    /// The inks frames tint their interiors with, by nesting depth parity.
    washes: [Color32; 2],
}

impl Tones {
    /// The ink a frame at this nesting depth tints its interior toward.
    fn wash(&self, depth: usize) -> Color32 {
        self.washes[depth % 2]
    }

    /// The colour, at full strength, of what a box at this depth stands on:
    /// the interior of the frame one level up, or the backdrop for a
    /// top-level box.
    fn ground(&self, depth: usize) -> Color32 {
        match depth.checked_sub(1) {
            Some(frame) => toward(self.background, self.wash(frame), WASH),
            None => self.background,
        }
    }
}

/// How a closed box paints, by the kind of element it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeafForm {
    /// A closed directory: a small open one, shaded as a frame at its depth.
    Directory,
    /// A file: a flat chip, quieter than a directory, close to the frame it
    /// stands in.
    File,
    /// A module, a type or a function: a solid box.
    Declaration,
}

impl LeafForm {
    fn of(kind: ElementKind) -> Self {
        match kind {
            ElementKind::Directory => Self::Directory,
            ElementKind::File => Self::File,
            ElementKind::Module | ElementKind::Type | ElementKind::Function => Self::Declaration,
        }
    }
}

/// The colours and the corner one box paints in. Every colour is a flat
/// step from the backdrop and therefore opaque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoxLook {
    fill: Color32,
    /// The border of a box neither selected nor hovered.
    resting_border: Color32,
    /// The border of a selected or hovered box.
    lit_border: Color32,
    corner: u8,
    name: Color32,
    /// The ink of what the box writes beside its name: a kind glyph or a
    /// file count.
    aside: Color32,
}

impl BoxLook {
    fn border(&self, attention: Attention) -> Color32 {
        if attention == Attention::RESTING {
            self.resting_border
        } else {
            self.lit_border
        }
    }
}

/// The look of a frame at this nesting depth. Its interior lies on the
/// backdrop and on the frames that hold it, and nothing is meant to read
/// through it, so it paints flat: translucent tints would add wherever
/// nesting stacks them, and the deepest frame would glow instead of
/// receding. A frame is the room its parts sit in, so its border stays a
/// step behind its name, under the pointer as well.
fn frame_look(tones: &Tones, depth: usize, ink: Color32, strength: Strength) -> BoxLook {
    let share = share_of(strength);
    let border = toward(tones.background, ink, FRAME_BORDER * share);
    BoxLook {
        fill: toward(tones.background, tones.wash(depth), WASH * share),
        resting_border: border,
        lit_border: border,
        corner: 6,
        name: toward(tones.background, ink, share),
        aside: toward(tones.background, ink, FILE_COUNT_INK * share),
    }
}

/// The look of a closed box at this depth, by the kind of element it
/// stands for, in the ink its status gives it.
///
/// A plain file chip is quieter than a declaration box at rest. Selected
/// or hovered, or carrying a status, it takes a declaration box's border
/// and name, so it stands out as clearly as one. The chip's quiet and the
/// focus's fade each cap the ink the chip keeps, and the lower cap holds:
/// they never multiply, so a faded chip reads as a faded declaration does.
fn leaf_look(
    kind: ElementKind,
    tones: &Tones,
    depth: usize,
    base: Color32,
    status: Option<&NodeStatus>,
    strength: Strength,
    attention: Attention,
) -> BoxLook {
    let form = LeafForm::of(kind);
    let ink = node_ink(base, status);
    let share = share_of(strength);
    let quiet = form == LeafForm::File && status.is_none();
    let kept = |chip: f32| if quiet { chip.min(share) } else { share };
    let named = if attention == Attention::RESTING {
        kept(CHIP_NAME)
    } else {
        share
    };
    let leaf = |fill: Color32| BoxLook {
        fill,
        resting_border: toward(tones.background, ink, LEAF_BORDER * kept(CHIP_BORDER)),
        lit_border: toward(
            tones.background,
            ink,
            if attention.hovered { 1.0 } else { LEAF_BORDER } * share,
        ),
        corner: 5,
        name: toward(tones.background, ink, named),
        aside: toward(tones.background, ink, GLYPH * named),
    };
    match form {
        LeafForm::Directory => frame_look(tones, depth, ink, strength),
        LeafForm::Declaration => leaf(shade(tones.background, tones.fill, strength)),
        LeafForm::File => leaf(toward(
            tones.background,
            toward(tones.ground(depth), tones.fill, CHIP_FILL),
            share,
        )),
    }
}

/// Paints a box's body: its fill, and its border at the width and in the
/// colour the reader's attention gives it.
fn paint_box(paint: &Paint<'_>, rect: Rect, look: &BoxLook, attention: Attention) {
    paint.painter.rect(
        rect,
        CornerRadius::same(look.corner),
        look.fill,
        Stroke::new(
            paint.stroke_width(attention.width()),
            look.border(attention),
        ),
        StrokeKind::Middle,
    );
}

/// Writes a frame's name in its top left corner and answers with the
/// rectangle it covers; None while the name is too small to read.
fn paint_frame_name(paint: &Paint<'_>, rect: Rect, label: &Label, look: &BoxLook) -> Option<Rect> {
    let font = paint.font()?;
    Some(paint.painter.text(
        rect.min + NAME_INSET * paint.camera.scaling,
        Align2::LEFT_TOP,
        label.text(),
        font,
        look.name,
    ))
}

/// Writes a closed directory's file count after its name, centred on the
/// name's line, and answers with the rectangle name and count cover
/// together. A label without a count, or a count too small to read, writes
/// nothing and answers the name alone.
fn paint_file_count(paint: &Paint<'_>, name: Rect, label: &Label, look: &BoxLook) -> Rect {
    let (Some(count), Some(font)) = (
        label.aside.count(),
        legible(FILE_COUNT_SIZE * paint.camera.scaling),
    ) else {
        return name;
    };
    let words = paint
        .painter
        .layout_no_wrap(count.words(), font, look.aside);
    let size = words.size();
    let at = pos2(
        name.max.x + FILE_COUNT_CLEARANCE * paint.camera.scaling,
        name.center().y - size.y / 2.0,
    );
    paint.painter.galley(at, words, look.aside);
    name.union(Rect::from_min_size(at, size))
}

/// What a summary block says: the frame's name across the middle, under it
/// how many boundaries the block hides, and the frame's mark labels in its
/// top right corner. Each part paints only while the block has room for it,
/// so a block too small even for its name reads as a solid mass - which
/// still tells the reader that something sits there.
///
/// The text is laid out in screen space, not in the world the camera scales.
/// A block appears exactly when the camera has pulled far enough back to
/// shrink its contents past reading, which is where a world-scaled font has
/// stopped reading too: the block would then be a large anonymous shape. It
/// takes the comfortable reading size instead, shrunk only as far as its own
/// screen box demands, so pulling back swaps a frame's contents for its name
/// the way a map swaps streets for a city.
///
/// A block alone earns screen-space text. A frame that shows its parts hangs
/// its name in a header strip that shrinks with the camera, and text held at
/// screen size would spill out of the strip and across the very children the
/// frame exists to show. A block has no children to spill onto: the name is
/// its whole content.
fn paint_block_text(
    paint: &Paint<'_>,
    rect: Rect,
    id: &ElementId,
    block: &Block,
    strength: Strength,
    ink: Color32,
) {
    let named = shade(paint.background, ink, strength);
    let label = paint.labels.label(id);
    let comfortable = FontId::proportional(LABEL_SIZE);
    let measured = paint
        .painter
        .layout_no_wrap(label.text(), comfortable, named)
        .size();
    let room = rect.size() - Vec2::splat(2.0 * BLOCK_MARGIN);
    let Some(size) = fitted_size(room, measured, LABEL_SIZE, LEGIBLE_FONT) else {
        return;
    };
    let font = FontId::proportional(size);
    let name = paint
        .painter
        .layout_no_wrap(label.text(), font.clone(), named);
    let center = rect.center();
    let counted = toward(paint.background, ink, GLYPH * share_of(strength));
    let count = (block.inside > 0).then(|| {
        paint.painter.layout_no_wrap(
            format!("{} inside", block.inside),
            FontId::proportional(font.size * COUNT_SIZE),
            counted,
        )
    });
    let (name_size, count_size) = (name.size(), count.as_ref().map_or(Vec2::ZERO, |c| c.size()));
    let both = vec2(name_size.x.max(count_size.x), name_size.y + count_size.y);
    let count = count.filter(|_| fits(both, rect));
    let top = match count {
        Some(_) => center.y - both.y / 2.0,
        None => center.y - name_size.y / 2.0,
    };
    let name_at = pos2(center.x - name_size.x / 2.0, top);
    paint.painter.galley(name_at, name, named);
    if let Some(count) = count {
        paint.painter.galley(
            pos2(center.x - count_size.x / 2.0, top + name_size.y),
            count,
            counted,
        );
    }
    // The marks keep the share of the name's size they have on a box the
    // camera scales, so they stop reading before the name does here too.
    let Some(font) = legible(size * MARK_SIZE / LABEL_SIZE) else {
        return;
    };
    let Some(row) = MarkRow::lay_out(&paint.painter, &label.marks, &font, |mark| {
        shade(paint.background, mark, strength)
    }) else {
        return;
    };
    let name = Rect::from_min_size(name_at, name_size);
    if let Some(place) = above_name(name, rect.shrink(BLOCK_MARGIN), row.size) {
        row.paint(&paint.painter, place);
    }
}

/// Writes a box's mark labels in its top right corner, on the line of the
/// name it already wrote there. Nothing paints while the labels are too
/// small to read or would come nearer the name than they stand to each
/// other.
fn paint_marks_beside(
    paint: &Paint<'_>,
    rect: Rect,
    name: Rect,
    marks: &[MarkTag],
    strength: Strength,
) {
    let Some(font) = paint.mark_font() else {
        return;
    };
    let Some(row) = MarkRow::lay_out(&paint.painter, marks, &font, |mark| {
        shade(paint.background, mark, strength)
    }) else {
        return;
    };
    let right = rect.max.x - NAME_INSET.x * paint.camera.scaling;
    if let Some(place) = beside_name(name, right, row.size, row.spacing) {
        row.paint(&paint.painter, place);
    }
}

/// The mark labels of one box laid out at one size, in the order the row
/// reads. Each label is plain text in the mark's own colour: no fill, no
/// border and no glyph, because those are how the picture marks a change.
struct MarkRow {
    labels: Vec<(Arc<Galley>, Color32)>,
    /// The space between two labels at this size.
    spacing: f32,
    size: Vec2,
}

impl MarkRow {
    /// The row of these marks at this font, each in the colour `ink` makes
    /// of the mark's own. None for a box without marks.
    fn lay_out(
        painter: &egui::Painter,
        marks: &[MarkTag],
        font: &FontId,
        ink: impl Fn(Color32) -> Color32,
    ) -> Option<Self> {
        if marks.is_empty() {
            return None;
        }
        let labels: Vec<(Arc<Galley>, Color32)> = marks
            .iter()
            .map(|mark| {
                let color = ink(mark.ink);
                (
                    painter.layout_no_wrap(mark.text.clone(), font.clone(), color),
                    color,
                )
            })
            .collect();
        let spacing = MARK_SPACING * font.size / MARK_SIZE;
        let size = row_size(labels.iter().map(|(galley, _)| galley.size()), spacing);
        Some(Self {
            labels,
            spacing,
            size,
        })
    }

    /// Writes the labels left to right across `place`, each centred on the
    /// row's line.
    fn paint(self, painter: &egui::Painter, place: Rect) {
        let middle = place.center().y;
        let mut left = place.min.x;
        for (galley, color) in self.labels {
            let size = galley.size();
            painter.galley(pos2(left, middle - size.y / 2.0), galley, color);
            left += size.x + self.spacing;
        }
    }
}

/// The extent of a row of labels of these sizes standing `spacing` apart.
fn row_size(labels: impl Iterator<Item = Vec2>, spacing: f32) -> Vec2 {
    let mut size = Vec2::ZERO;
    for (index, label) in labels.enumerate() {
        size.x += label.x + if index > 0 { spacing } else { 0.0 };
        size.y = size.y.max(label.y);
    }
    size
}

/// Where a row of mark labels stands on the line of a name: flush against
/// `right` and centred on the name's line. None where the row would come
/// nearer the name than `clearance`, so a label never covers a name.
fn beside_name(name: Rect, right: f32, row: Vec2, clearance: f32) -> Option<Rect> {
    let place = Rect::from_min_size(pos2(right - row.x, name.center().y - row.y / 2.0), row);
    (place.min.x >= name.max.x + clearance).then_some(place)
}

/// Where a row of mark labels stands in a summary block: in the top right
/// corner of the block's inner `room`, above the name across the block's
/// middle. None where the block is too narrow for the row or too flat to
/// hold it above the name.
fn above_name(name: Rect, room: Rect, row: Vec2) -> Option<Rect> {
    let place = Rect::from_min_size(pos2(room.max.x - row.x, room.min.y), row);
    (place.min.x >= room.min.x && place.max.y <= name.min.y).then_some(place)
}

/// Whether a run of text fits inside a summary block, its margin included.
fn fits(text: Vec2, rect: Rect) -> bool {
    text.x + 2.0 * BLOCK_MARGIN <= rect.width() && text.y + 2.0 * BLOCK_MARGIN <= rect.height()
}

/// The size a run of text paints at inside the room it is given: the size
/// asked for while the text already fits, shrunk in proportion while it does
/// not, and nothing at all once the fit would fall below the floor of
/// legibility. Both extents bind, so a wide flat box shrinks the text as
/// readily as a narrow one.
///
/// A glyph scales with its point size, so measuring the run once at the
/// desired size answers for every smaller size as well.
fn fitted_size(room: Vec2, at_desired: Vec2, desired: f32, floor: f32) -> Option<f32> {
    let share = |room: f32, needed: f32| {
        if needed > 0.0 {
            room / needed
        } else {
            f32::INFINITY
        }
    };
    let fitted = desired
        * share(room.x, at_desired.x)
            .min(share(room.y, at_desired.y))
            .min(1.0);
    (fitted >= floor).then_some(fitted)
}

/// Draws one pass of the strokes: the ones that lie under the boxes, or the
/// lit ones that lie over them. Each stroke carries its arrowhead and its
/// marks into whichever pass it belongs to, so a lifted connection arrives
/// whole.
fn paint_edges(
    paint: &Paint<'_>,
    content: &Content<'_>,
    strokes: &Strokes,
    pointed: &Pointed<'_>,
    emphasis: &Emphasis,
    over: bool,
) {
    for (place, &index) in strokes.shown.iter().enumerate() {
        if emphasis.lifted[place] != over {
            continue;
        }
        let stroke = &strokes.drawn[index];
        let Some(route) = &stroke.route else {
            continue;
        };
        let points = &stroke.screen;
        let bundle = &stroke.bundle;
        let visual = |edge: usize| &content.edges[edge];
        // A stroke draws in the manner of the edge it answers for, and a
        // merged one gathers edges of the current architecture alone.
        let lead = visual(bundle.lead);
        let ink = edge_ink(
            paint.base,
            lead.status,
            agreed(
                bundle
                    .members
                    .iter()
                    .map(|edge| paint.direction(&visual(*edge).relation)),
            ),
        );
        let selected = bundle.any(|edge| content.selected_edge == Some(&visual(edge).relation));
        let hovered = pointed.edge == Some(index);
        let share = stroke_share(
            route.scope,
            route.crowd,
            emphasis.strengths[place],
            selected || hovered,
            paint.focus.is_some(),
        );
        let color = toward(paint.background, ink, share);
        let width = edge_width(bundle.weight, route.scope)
            + if selected {
                SELECTED_WIDTH
            } else if hovered {
                HOVER_WIDTH
            } else {
                0.0
            };
        let pen = Stroke::new(paint.stroke_width(width), color);
        if matches!(
            lead.status,
            EdgeStatus::Existing | EdgeStatus::PartiallySevered { .. }
        ) {
            paint.painter.add(Shape::line(points.clone(), pen));
        } else {
            let dash = paint.camera.scaling.max(DASH_FLOOR);
            let pieces = dashes(
                points,
                DASH * dash,
                DASH_GAP * dash,
                paint.viewport.expand(OVERHANG),
            );
            paint.painter.extend(
                pieces
                    .into_iter()
                    .map(|piece| Shape::line_segment(piece, pen)),
            );
        }
        arrow_head(&paint.painter, points, color, paint.camera.scaling);
        if matches!(lead.status, EdgeStatus::PartiallySevered { .. }) {
            // The mark sits just short of the arrowhead: the reader looks
            // there to see what arrives, so that is where the plan speaks.
            paint.painter.circle_filled(
                points[(points.len() - 1) * 9 / 10],
                (4.0 * paint.camera.scaling).max(2.5),
                SEVERED,
            );
        }
        if bundle.any(|edge| visual(edge).annotated) {
            paint.painter.circle_filled(
                points[points.len() / 2],
                (4.0 * paint.camera.scaling).max(2.0),
                color,
            );
        }
    }
}

/// How thick an edge draws before selection and hover add to it: the weight
/// enters as its square root, so a boundary that answers ten dependencies
/// reads heavier than one that answers two without swallowing the picture.
fn edge_width(weight: usize, scope: Scope) -> f32 {
    let further = f32::from(u16::try_from(weight.saturating_sub(1)).unwrap_or(u16::MAX));
    let width = (EDGE_WIDTH + WEIGHT_WIDTH * further.sqrt()).min(MAX_EDGE_WIDTH);
    match scope {
        Scope::Intra => width * INTRA_WIDTH,
        Scope::Cross => width,
    }
}

/// How much of its ink one stroke keeps: how far it reaches, how much
/// company it keeps, and what the reader asked about.
///
/// A stroke answers the reader when the pointer holds it, when it is the
/// selected connection, or when a standing selection lights it. An answer
/// keeps every drop of its ink: it already paints over the boxes, and
/// holding it back for the room it runs in or the company it keeps buries
/// the very thing the reader asked to see.
///
/// Everything else falls back for its reach and its crowd: an internal edge
/// stays behind the crossings, and a stroke among many stays behind one
/// that runs alone. With nothing selected every stroke stands focused, so
/// the reach and the crowd are the whole of what separates the picture.
///
/// The three reasons meet in one share, and the caller steps once from the
/// backdrop with it: stepping once per reason would round three times, and
/// a stroke that crosses another would still add ink where they meet.
fn stroke_share(
    scope: Scope,
    crowd: usize,
    strength: Strength,
    asked_about: bool,
    selection_stands: bool,
) -> f32 {
    let answering = asked_about || (selection_stands && strength == Strength::Focused);
    let held_back = if answering {
        1.0
    } else {
        scope_ink(scope) * crowd_ink(crowd)
    };
    held_back * share_of(strength)
}

/// How much of its ink a stroke keeps for the reach it has: an edge that
/// stays inside one top-level boundary is not the picture's subject.
fn scope_ink(scope: Scope) -> f32 {
    match scope {
        Scope::Intra => INTRA,
        Scope::Cross => 1.0,
    }
}

/// How much of its ink a stroke keeps among the strokes that share its
/// busiest side. Thickness already carries what an edge stands for; this
/// carries how much company it keeps, so the two never speak over each
/// other. The fall is even from one stroke to a full side, so a side that
/// gains one more arrival never jumps.
fn crowd_ink(crowd: usize) -> f32 {
    let company = f32::from(u16::try_from(crowd.saturating_sub(1)).unwrap_or(u16::MAX));
    1.0 - (1.0 - CROWD_INK) * (company / (CROWD_FULL - 1.0)).min(1.0)
}

fn paint_leaves(
    paint: &Paint<'_>,
    content: &Content<'_>,
    summary: &Summary,
    hovered: Option<&ElementId>,
) {
    let tones = paint.tones();
    for leaf in &content.layout.leaves {
        let id = &leaf.id;
        if summary.hides(id) {
            continue;
        }
        let rect = paint.camera.mul_rect(content.layout.rects[id]);
        if !on_screen(rect, paint.viewport) {
            continue;
        }
        let kind = content
            .view
            .element(id)
            .map(Element::kind)
            .expect("every leaf is an element of the view");
        let strength = paint.element(id);
        let attention = Attention::of(content, id, hovered);
        let look = leaf_look(
            kind,
            &tones,
            leaf.depth,
            paint.base,
            content.nodes.get(id),
            strength,
            attention,
        );
        // Leaves paint after the edges that run under them. Every look is
        // opaque, a faded one included, so such an edge stays hidden under
        // the box instead of half-showing through it.
        paint_box(paint, rect, &look, attention);
        let label = paint.labels.label(id);
        // A closed directory names itself in its top left corner, where its
        // name stays when it opens, and writes its file count after the
        // name. A file or a declaration without marks names itself across
        // its middle; one with marks names itself in its top left corner, so
        // the row of mark labels has the line beside the name.
        let written = match LeafForm::of(kind) {
            LeafForm::Directory => paint_frame_name(paint, rect, &label, &look)
                .map(|name| paint_file_count(paint, name, &label, &look)),
            LeafForm::File | LeafForm::Declaration => paint.font().map(|font| {
                let scaling = paint.camera.scaling;
                paint_leaf_label(
                    &paint.painter,
                    |line| {
                        if label.marks.is_empty() {
                            rect.center() - line / 2.0
                        } else {
                            rect.min + NAME_INSET * scaling
                        }
                    },
                    &label,
                    &font,
                    look.name,
                    look.aside,
                )
            }),
        };
        if let Some(written) = written {
            paint_marks_beside(paint, rect, written, &label.marks, strength);
        }
    }
}

/// Writes a leaf's glyph and name as one line, its top left corner where
/// `place` puts a line of that extent, and answers with the rectangle the
/// line covers. The kind glyph paints dimmer than the name beside it: the
/// name is the subject, the glyph only says what kind of thing carries it.
/// Both colors arrive ready, each blended from the backdrop in one step, so
/// neither is a shade of the other. Layout measures glyph and name
/// together, so the pair always fits.
fn paint_leaf_label(
    painter: &egui::Painter,
    place: impl FnOnce(Vec2) -> Pos2,
    label: &Label,
    font: &FontId,
    named: Color32,
    glyphed: Color32,
) -> Rect {
    let name = painter.layout_no_wrap(label.name.clone(), font.clone(), named);
    let glyph = label
        .aside
        .glyph()
        .map(|glyph| painter.layout_no_wrap(glyph.to_owned(), font.clone(), glyphed));
    let gap = font.size * GLYPH_GAP;
    let glyph_extent = glyph
        .as_ref()
        .map_or(Vec2::ZERO, |glyph| glyph.size() + vec2(gap, 0.0));
    let line = vec2(
        glyph_extent.x + name.size().x,
        glyph_extent.y.max(name.size().y),
    );
    let corner = place(line);
    let middle = corner.y + line.y / 2.0;
    let mut left = corner.x;
    if let Some(glyph) = glyph {
        let size = glyph.size();
        painter.galley(pos2(left, middle - size.y / 2.0), glyph, glyphed);
        left += size.x + gap;
    }
    let size = name.size();
    painter.galley(pos2(left, middle - size.y / 2.0), name, named);
    Rect::from_min_size(corner, line)
}

/// The pieces of a dashed line that can put ink inside `window`.
///
/// The pattern is anchored at the line's start and runs on unbroken across
/// its corners, as egui's dashed line lays it: a dash of `on` and a gap of
/// `off`, over and over, and a dash that turns a corner is one piece on each
/// side of it. Only the stretches of the line inside the window build pieces; the
/// rest carries the pattern's phase forward and nothing else, so a line far
/// longer than the screen costs what its visible part costs and the dashes
/// the reader sees lie exactly where the whole line would put them.
fn dashes(points: &[Pos2], on: f32, off: f32, window: Rect) -> Vec<[Pos2; 2]> {
    let period = on + off;
    let mut pieces = Vec::new();
    // How far into the pattern the current segment begins.
    let mut phase = 0.0_f32;
    for pair in points.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let run = end - start;
        let length = run.length();
        if length <= 0.0 {
            continue;
        }
        if let Some((enter, exit)) = crossing(start, end, window) {
            let (enter, exit) = (enter * length, exit * length);
            let at = |along: f32| start + run * (along / length);
            // Along the segment, the dashes begin at a whole number of
            // periods less the phase. The first one built is the first
            // that ends past the point where the segment enters the window.
            let mut begin = (((enter + phase - on) / period).floor() + 1.0) * period - phase;
            while begin < exit {
                let (from, to) = (begin.max(0.0), (begin + on).min(length));
                if to > from {
                    pieces.push([at(from), at(to)]);
                }
                begin += period;
            }
        }
        phase = (phase + length).rem_euclid(period);
    }
    pieces
}

/// The stretch of the segment from `start` to `end` that lies inside
/// `window`, as shares of the way along it; None where the segment misses
/// the window.
fn crossing(start: Pos2, end: Pos2, window: Rect) -> Option<(f32, f32)> {
    let run = end - start;
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    // Each side of the window, as how fast the segment heads past it and how
    // much room the start has before it does.
    for (heading, room) in [
        (-run.x, start.x - window.min.x),
        (run.x, window.max.x - start.x),
        (-run.y, start.y - window.min.y),
        (run.y, window.max.y - start.y),
    ] {
        if heading == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if heading < 0.0 {
            enter = enter.max(room / heading);
        } else {
            exit = exit.min(room / heading);
        }
    }
    (enter <= exit).then_some((enter, exit))
}

fn arrow_head(painter: &egui::Painter, points: &[Pos2], color: Color32, zoom: f32) {
    let &[.., before, tip] = points else {
        return;
    };
    let direction = (tip - before).normalized();
    if !direction.is_finite() {
        return;
    }
    let normal = vec2(-direction.y, direction.x);
    let length = (10.0 * zoom).clamp(6.0, 20.0);
    let left = tip - direction * length + normal * (length / 2.0);
    let right = tip - direction * length - normal * (length / 2.0);
    painter.add(Shape::convex_polygon(
        vec![tip, left, right],
        color,
        Stroke::NONE,
    ));
}

/// Whether the pointer can be within [`EDGE_REACH`] of a line that stays
/// inside this screen box. A line never leaves its own box, so a pointer
/// further than the reach from the box is further than the reach from every
/// point of the line, and the walk over those points can be skipped.
fn within_reach(bounds: Rect, pointer: Pos2) -> bool {
    bounds.expand(EDGE_REACH).contains(pointer)
}

fn nearest_curve(strokes: &[DrawnEdge], pointer: Pos2, camera: TSTransform) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (index, stroke) in strokes.iter().enumerate() {
        let Some(curve) = &stroke.curve else {
            continue;
        };
        if !within_reach(camera.mul_rect(curve.bounds), pointer) {
            continue;
        }
        for pair in stroke.screen.windows(2) {
            let distance = distance_to_segment(pointer, pair[0], pair[1]);
            if distance < EDGE_REACH && best.is_none_or(|(closest, _)| distance < closest) {
                best = Some((distance, index));
            }
        }
    }
    best.map(|(_, index)| index)
}

fn distance_to_segment(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length_squared = ab.length_sq();
    if length_squared == 0.0 {
        return (point - a).length();
    }
    let t = ((point - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    (point - (a + ab * t)).length()
}

/// The rectangle the whole picture occupies in world coordinates.
pub(crate) fn world_bounds(layout: &Layout) -> Rect {
    layout
        .rects
        .values()
        .fold(Rect::NOTHING, |acc, rect| acc.union(*rect))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use cutaway_architecture::RelationKind;

    use super::*;
    use crate::fixture::add;
    use crate::focus::{Selected, focus_of};
    use crate::layout::Nested;

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    /// One frame around two leaves, with the boxes the layout would give
    /// them.
    fn frame_of_leaves() -> (ArchitectureGraph, Layout) {
        let mut graph = ArchitectureGraph::new();
        for element in ["a", "a/one.rs", "a/two.rs"] {
            add(&mut graph, element);
        }
        for inner in ["a/one.rs", "a/two.rs"] {
            graph
                .add_relation(Relation {
                    from: id("a"),
                    to: id(inner),
                    kind: RelationKind::Contains,
                })
                .unwrap();
        }
        let layout = Layout {
            rects: BTreeMap::from([
                (
                    id("a"),
                    Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 160.0)),
                ),
                (
                    id("a/one.rs"),
                    Rect::from_min_size(pos2(20.0, 40.0), vec2(100.0, 30.0)),
                ),
                (
                    id("a/two.rs"),
                    Rect::from_min_size(pos2(20.0, 100.0), vec2(100.0, 30.0)),
                ),
            ]),
            containers: vec![Nested {
                id: id("a"),
                depth: 0,
            }],
            leaves: vec![
                Nested {
                    id: id("a/one.rs"),
                    depth: 1,
                },
                Nested {
                    id: id("a/two.rs"),
                    depth: 1,
                },
            ],
        };
        (graph, layout)
    }

    #[test]
    fn no_interaction_target_hides_under_a_summary_block() {
        let (view, layout) = frame_of_leaves();
        let summary = summarize(&view, &layout, 0.1);

        let targets = targets(&layout, &summary);
        assert_eq!(
            targets.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![&id("a")],
            "the block alone answers the pointer"
        );
        assert_eq!(
            targets[0].1,
            layout.rects[&id("a")],
            "a block answers over its whole box, as a leaf does"
        );
    }

    #[test]
    fn a_frame_that_shows_its_parts_answers_on_its_header_alone() {
        let (view, layout) = frame_of_leaves();
        let summary = summarize(&view, &layout, 1.0);

        let targets = targets(&layout, &summary);
        assert_eq!(targets.len(), 3);
        assert_eq!(targets[0].0, &id("a"));
        assert_eq!(
            targets[0].1,
            header_of(layout.rects[&id("a")]),
            "a frame around its parts answers on its header strip alone"
        );
    }

    /// The extent of one name at [`LABEL_SIZE`], as the painter measures it.
    const MEASURED: Vec2 = Vec2::new(100.0, 15.0);

    #[test]
    fn a_block_with_room_for_its_name_paints_it_at_reading_size() {
        assert_eq!(
            fitted_size(vec2(400.0, 200.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT),
            Some(LABEL_SIZE),
            "a name that already fits is never enlarged either"
        );
    }

    #[test]
    fn a_name_wider_than_its_block_shrinks_until_it_fits() {
        let fitted = fitted_size(vec2(50.0, 200.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT)
            .expect("half the width still reads");
        assert!((fitted - LABEL_SIZE / 2.0).abs() < 0.01, "{fitted}");
    }

    #[test]
    fn a_flat_block_shrinks_its_name_to_the_height_it_has() {
        let fitted = fitted_size(vec2(400.0, 7.5), MEASURED, LABEL_SIZE, LEGIBLE_FONT)
            .expect("half the height still reads");
        assert!((fitted - LABEL_SIZE / 2.0).abs() < 0.01, "{fitted}");
    }

    #[test]
    fn a_name_that_would_shrink_past_reading_paints_nothing() {
        assert_eq!(
            fitted_size(vec2(20.0, 200.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT),
            None,
            "a fifth of the width falls below the legible floor"
        );
        assert_eq!(
            fitted_size(vec2(-4.0, 200.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT),
            None,
            "a box smaller than its own margins holds no text"
        );
    }

    #[test]
    fn a_block_label_never_scales_with_the_camera() {
        let far_out = fitted_size(vec2(400.0, 200.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT);
        let close_in = fitted_size(vec2(4000.0, 2000.0), MEASURED, LABEL_SIZE, LEGIBLE_FONT);
        assert_eq!(
            far_out, close_in,
            "the block's screen box decides the size, and nothing else does"
        );
    }

    #[test]
    fn a_mark_label_never_outlives_the_name_beside_it() {
        let mut shrinking_past_the_label_alone = false;
        for step in 1..=400_u16 {
            let zoom = f32::from(step) / 200.0;
            let name = legible(LABEL_SIZE * zoom);
            let mark = legible(MARK_SIZE * zoom);
            assert!(
                mark.is_none() || name.is_some(),
                "at {zoom} the label reads beside a name that does not"
            );
            shrinking_past_the_label_alone |= mark.is_none() && name.is_some();
        }
        assert!(
            shrinking_past_the_label_alone,
            "the label is the smaller text and stops reading first"
        );
    }

    /// A name line from x 10 to 110, 15 high.
    const NAME_LINE: Rect = Rect {
        min: Pos2::new(10.0, 6.0),
        max: Pos2::new(110.0, 21.0),
    };

    #[test]
    fn a_row_of_mark_labels_stands_flush_right_on_the_line_of_the_name() {
        let place = beside_name(NAME_LINE, 200.0, vec2(50.0, 9.0), 6.0).unwrap();
        assert!((place.max.x - 200.0).abs() < 0.01);
        assert!((place.center().y - NAME_LINE.center().y).abs() < 0.01);
        assert!(!place.intersects(NAME_LINE));
    }

    #[test]
    fn a_row_of_mark_labels_that_would_reach_the_name_is_not_written() {
        assert_eq!(
            beside_name(NAME_LINE, 160.0, vec2(50.0, 9.0), 6.0),
            None,
            "the row would start 6 short of the spacing it keeps from the name"
        );
        assert!(beside_name(NAME_LINE, 166.0, vec2(50.0, 9.0), 6.0).is_some());
    }

    #[test]
    fn a_blocks_row_of_mark_labels_stands_in_its_corner_above_its_name() {
        let room = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 100.0));
        let name = Rect::from_center_size(room.center(), vec2(80.0, 15.0));
        let place = above_name(name, room, vec2(50.0, 9.0)).unwrap();
        assert_eq!(place.right_top(), room.right_top());
        assert!(!place.intersects(name));
    }

    #[test]
    fn a_block_too_flat_or_too_narrow_for_its_row_of_mark_labels_writes_none() {
        let flat = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 20.0));
        let name = Rect::from_center_size(flat.center(), vec2(80.0, 15.0));
        assert_eq!(above_name(name, flat, vec2(50.0, 9.0)), None);
        let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(40.0, 100.0));
        let name = Rect::from_center_size(narrow.center(), vec2(30.0, 15.0));
        assert_eq!(above_name(name, narrow, vec2(50.0, 9.0)), None);
    }

    #[test]
    fn a_row_of_mark_labels_spans_its_labels_and_the_spacing_between_them() {
        let row = row_size([vec2(30.0, 9.0), vec2(20.0, 10.0)].into_iter(), 6.0);
        assert_eq!(row, vec2(56.0, 10.0));
        assert_eq!(row_size(std::iter::empty(), 6.0), Vec2::ZERO);
    }

    /// A dark canvas and its text: the pair every mark blends between.
    const BACKDROP: Color32 = Color32::from_rgb(27, 27, 27);
    const INK: Color32 = Color32::from_rgb(140, 140, 140);
    /// A light canvas and its text. The picture reads on either, so every
    /// invariant about colour answers for both.
    const LIGHT_BACKDROP: Color32 = Color32::from_rgb(248, 248, 248);
    const LIGHT_INK: Color32 = Color32::from_rgb(60, 60, 60);
    const THEMES: [(Color32, Color32); 2] = [(BACKDROP, INK), (LIGHT_BACKDROP, LIGHT_INK)];
    /// Every colour the picture speaks in beside the ink of its theme.
    const ACCENTS: [Color32; 5] = [SEVERED, DRAWN, MODIFIED, DEPENDENCY, DEPENDENT];
    /// How far apart two marks must lie in some channel to read as two
    /// marks. A smaller difference is one nobody sees, and two colours
    /// nobody can tell apart say the same thing.
    const SEPARATION: i32 = 6;

    fn apart(one: Color32, other: Color32) -> bool {
        let channels = |color: Color32| [color.r(), color.g(), color.b()].map(i32::from);
        channels(one)
            .into_iter()
            .zip(channels(other))
            .any(|(one, other)| (one - other).abs() >= SEPARATION)
    }

    #[test]
    fn a_mark_with_no_ink_left_is_the_backdrop_itself() {
        assert_eq!(toward(BACKDROP, INK, 0.0), BACKDROP);
    }

    #[test]
    fn a_mark_at_full_strength_paints_the_ink_it_was_given() {
        assert_eq!(toward(BACKDROP, INK, 1.0), INK);
        assert_eq!(toward(BACKDROP, SEVERED, 1.0), SEVERED);
    }

    #[test]
    fn a_weakened_mark_is_never_translucent() {
        for (backdrop, theme) in THEMES {
            for share in [0.0, FADE, CONTEXT, 0.99, 1.0] {
                for ink in ACCENTS.into_iter().chain([theme]) {
                    assert_eq!(
                        toward(backdrop, ink, share).a(),
                        255,
                        "share {share} of {ink:?} must cover what it paints over"
                    );
                }
            }
        }
    }

    #[test]
    fn two_faded_marks_over_each_other_read_as_one() {
        let first = toward(BACKDROP, SEVERED, FADE);
        let second = toward(BACKDROP, SEVERED, FADE);
        assert_eq!(
            first, second,
            "the same backdrop, ink and share answer the same color, and an \
             opaque one covers its twin exactly"
        );
    }

    #[test]
    fn every_color_the_picture_speaks_in_stays_apart_from_the_rest() {
        for (backdrop, theme) in THEMES {
            for share in [FADE, CONTEXT, 1.0] {
                let marks: Vec<Color32> = ACCENTS
                    .into_iter()
                    .chain([theme])
                    .map(|ink| toward(backdrop, ink, share))
                    .collect();
                for (index, mark) in marks.iter().enumerate() {
                    assert!(
                        apart(*mark, backdrop),
                        "at share {share}, {mark:?} must lift off {backdrop:?}"
                    );
                    for other in &marks[index + 1..] {
                        assert!(
                            apart(*mark, *other),
                            "at share {share} on {backdrop:?}, {mark:?} and {other:?} \
                             read as one colour"
                        );
                    }
                }
            }
        }
    }

    /// The tones of each theme, with the ink its boxes speak in: the dark
    /// canvas fills toward its deepest background, the light one toward
    /// white.
    fn toned() -> [(Tones, Color32); 2] {
        let dark_fill = Color32::from_rgb(10, 10, 10);
        [
            (
                Tones {
                    background: BACKDROP,
                    fill: dark_fill,
                    washes: [INK, dark_fill],
                },
                INK,
            ),
            (
                Tones {
                    background: LIGHT_BACKDROP,
                    fill: Color32::WHITE,
                    washes: [LIGHT_INK, Color32::WHITE],
                },
                LIGHT_INK,
            ),
        ]
    }

    const STRENGTHS: [Strength; 3] = [Strength::Focused, Strength::Context, Strength::Faded];
    const KINDS: [ElementKind; 5] = [
        ElementKind::Directory,
        ElementKind::File,
        ElementKind::Module,
        ElementKind::Type,
        ElementKind::Function,
    ];
    const SELECTED: Attention = Attention {
        selected: true,
        hovered: false,
    };
    const HOVERED: Attention = Attention {
        selected: false,
        hovered: true,
    };
    const ATTENTIONS: [Attention; 4] = [
        Attention::RESTING,
        SELECTED,
        HOVERED,
        Attention {
            selected: true,
            hovered: true,
        },
    ];

    /// How far a colour stands from the backdrop, in its furthest channel.
    fn contrast(color: Color32, backdrop: Color32) -> i32 {
        let channels = |color: Color32| [color.r(), color.g(), color.b()].map(i32::from);
        channels(color)
            .into_iter()
            .zip(channels(backdrop))
            .map(|(one, other)| (one - other).abs())
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn a_closed_directory_paints_as_an_open_one_at_its_depth() {
        for (tones, ink) in toned() {
            for depth in 0..4 {
                for strength in STRENGTHS {
                    for attention in ATTENTIONS {
                        assert_eq!(
                            leaf_look(
                                ElementKind::Directory,
                                &tones,
                                depth,
                                ink,
                                None,
                                strength,
                                attention
                            ),
                            frame_look(&tones, depth, ink, strength),
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_closed_directory_reads_apart_from_the_frame_it_stands_in() {
        for (tones, ink) in toned() {
            for depth in 1..4 {
                let closed = leaf_look(
                    ElementKind::Directory,
                    &tones,
                    depth,
                    ink,
                    None,
                    Strength::Focused,
                    Attention::RESTING,
                );
                let around = frame_look(&tones, depth - 1, ink, Strength::Focused);
                assert!(apart(closed.fill, around.fill), "at depth {depth}");
            }
        }
    }

    #[test]
    fn a_closed_directory_writes_its_file_count_dimmer_than_its_name() {
        for (tones, ink) in toned() {
            for strength in STRENGTHS {
                let look = leaf_look(
                    ElementKind::Directory,
                    &tones,
                    1,
                    ink,
                    None,
                    strength,
                    Attention::RESTING,
                );
                assert!(
                    contrast(look.aside, tones.background) < contrast(look.name, tones.background)
                );
            }
        }
    }

    #[test]
    fn a_resting_file_is_quieter_than_a_closed_directory_and_a_declaration() {
        for (tones, ink) in toned() {
            let look = |kind| {
                leaf_look(
                    kind,
                    &tones,
                    1,
                    ink,
                    None,
                    Strength::Focused,
                    Attention::RESTING,
                )
            };
            let file = look(ElementKind::File);
            for louder in [ElementKind::Directory, ElementKind::Function] {
                let louder = look(louder);
                assert!(
                    contrast(file.resting_border, tones.background)
                        < contrast(louder.resting_border, tones.background)
                );
            }
            let declaration = look(ElementKind::Function);
            assert!(
                contrast(file.name, tones.background)
                    < contrast(declaration.name, tones.background)
            );
            assert!(
                contrast(file.aside, tones.background)
                    < contrast(declaration.aside, tones.background)
            );
        }
    }

    #[test]
    fn a_selected_or_hovered_file_stands_out_as_a_declaration_does() {
        for (tones, ink) in toned() {
            for strength in STRENGTHS {
                for attention in [SELECTED, HOVERED] {
                    let look = |kind| leaf_look(kind, &tones, 1, ink, None, strength, attention);
                    let (file, declaration) =
                        (look(ElementKind::File), look(ElementKind::Function));
                    assert_eq!(file.border(attention), declaration.border(attention));
                    assert_eq!(file.name, declaration.name);
                    assert_eq!(file.aside, declaration.aside);
                }
            }
        }
    }

    #[test]
    fn a_file_carrying_a_status_writes_it_as_strongly_as_a_declaration_does() {
        for (tones, ink) in toned() {
            for status in [NodeStatus::Added, NodeStatus::Removed, NodeStatus::Modified] {
                for strength in STRENGTHS {
                    for attention in ATTENTIONS {
                        let look = |kind| {
                            leaf_look(kind, &tones, 1, ink, Some(&status), strength, attention)
                        };
                        let (file, declaration) =
                            (look(ElementKind::File), look(ElementKind::Function));
                        assert_eq!(file.border(attention), declaration.border(attention));
                        assert_eq!(file.name, declaration.name);
                        assert_eq!(file.aside, declaration.aside);
                    }
                }
            }
        }
    }

    #[test]
    fn a_faded_file_reads_at_least_as_strongly_as_a_faded_declaration() {
        for (tones, ink) in toned() {
            for attention in ATTENTIONS {
                let look = |kind| leaf_look(kind, &tones, 1, ink, None, Strength::Faded, attention);
                let (file, declaration) = (look(ElementKind::File), look(ElementKind::Function));
                let against = |color| contrast(color, tones.background);
                assert!(against(file.border(attention)) >= against(declaration.border(attention)));
                assert!(against(file.name) >= against(declaration.name));
                assert!(against(file.aside) >= against(declaration.aside));
            }
        }
    }

    #[test]
    fn every_declaration_kind_paints_alike() {
        for (tones, ink) in toned() {
            for strength in STRENGTHS {
                for attention in ATTENTIONS {
                    let look = |kind| leaf_look(kind, &tones, 2, ink, None, strength, attention);
                    let function = look(ElementKind::Function);
                    assert_eq!(look(ElementKind::Module), function);
                    assert_eq!(look(ElementKind::Type), function);
                }
            }
        }
    }

    #[test]
    fn a_file_lies_closer_to_the_frame_it_stands_in_than_a_declaration_does() {
        for (tones, ink) in toned() {
            for depth in 0..4 {
                let look = |kind| {
                    leaf_look(
                        kind,
                        &tones,
                        depth,
                        ink,
                        None,
                        Strength::Focused,
                        Attention::RESTING,
                    )
                };
                let ground = tones.ground(depth);
                let file = look(ElementKind::File).fill;
                assert!(
                    contrast(file, ground) < contrast(look(ElementKind::Function).fill, ground),
                    "at depth {depth}"
                );
            }
        }
    }

    #[test]
    fn a_top_level_file_stands_on_the_backdrop() {
        for (tones, _) in toned() {
            assert_eq!(tones.ground(0), tones.background);
        }
    }

    #[test]
    fn a_declaration_paints_as_a_solid_box() {
        for (tones, ink) in toned() {
            for strength in STRENGTHS {
                let share = share_of(strength);
                let look = |attention| {
                    leaf_look(
                        ElementKind::Function,
                        &tones,
                        2,
                        ink,
                        None,
                        strength,
                        attention,
                    )
                };
                let resting = look(Attention::RESTING);
                assert_eq!(resting.fill, shade(tones.background, tones.fill, strength));
                assert_eq!(
                    resting.border(Attention::RESTING),
                    toward(tones.background, ink, 0.8 * share)
                );
                assert_eq!(resting.name, toward(tones.background, ink, share));
                assert_eq!(look(SELECTED).border(SELECTED), resting.resting_border);
                assert_eq!(
                    look(HOVERED).border(HOVERED),
                    toward(tones.background, ink, share)
                );
            }
        }
    }

    #[test]
    fn a_frame_border_holds_its_ink_under_the_pointer_and_the_selection() {
        for (tones, ink) in toned() {
            let look = frame_look(&tones, 1, ink, Strength::Focused);
            for attention in ATTENTIONS {
                assert_eq!(look.border(attention), look.resting_border);
            }
        }
    }

    #[test]
    fn the_border_widens_under_the_pointer_and_further_under_the_selection() {
        assert!(Attention::RESTING.width() < HOVERED.width());
        assert!(HOVERED.width() < SELECTED.width());
    }

    #[test]
    fn every_box_hides_what_runs_under_it() {
        for (tones, ink) in toned() {
            for kind in KINDS {
                for depth in 0..4 {
                    for strength in STRENGTHS {
                        for attention in ATTENTIONS {
                            let look =
                                leaf_look(kind, &tones, depth, ink, None, strength, attention);
                            for color in [look.fill, look.border(attention), look.name, look.aside]
                            {
                                assert_eq!(color.a(), 255, "{kind:?} at depth {depth}");
                            }
                        }
                    }
                }
            }
        }
    }

    fn depends(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::DependsOn,
        }
    }

    /// a ⊃ {a/one.rs, a/two.rs} beside the leaf b. a/one.rs reaches
    /// b, b reaches a/two.rs, and a/one.rs reaches a/two.rs within
    /// the frame.
    fn wired() -> (ArchitectureGraph, Vec<Relation>) {
        let (mut graph, _) = frame_of_leaves();
        add(&mut graph, "b");
        let edges = vec![
            depends("a/one.rs", "b"),
            depends("b", "a/two.rs"),
            depends("a/one.rs", "a/two.rs"),
        ];
        (graph, edges)
    }

    /// Which way one edge of that picture runs while `selected` stands
    /// selected.
    fn direction_of(from: &str, to: &str, selected: &str) -> Option<Direction> {
        let (view, edges) = wired();
        let selection = id(selected);
        focus_of(&view, &edges, Selected::Node(&selection)).direction(&depends(from, to))
    }

    #[test]
    fn a_connection_leaving_the_selection_wears_the_dependency_color() {
        assert_eq!(
            edge_ink(
                INK,
                EdgeStatus::Existing,
                direction_of("a/one.rs", "b", "a")
            ),
            DEPENDENCY,
            "the selection depends on what its connection reaches"
        );
    }

    #[test]
    fn a_connection_arriving_at_the_selection_wears_the_dependent_color() {
        assert_eq!(
            edge_ink(
                INK,
                EdgeStatus::Existing,
                direction_of("b", "a/two.rs", "a")
            ),
            DEPENDENT
        );
    }

    #[test]
    fn a_connection_inside_the_selection_keeps_the_pictures_own_ink() {
        assert_eq!(
            edge_ink(
                INK,
                EdgeStatus::Existing,
                direction_of("a/one.rs", "a/two.rs", "a")
            ),
            INK,
            "internal wiring answers neither question the selection asks"
        );
    }

    #[test]
    fn nothing_takes_a_direction_while_nothing_is_selected() {
        assert_eq!(edge_ink(INK, EdgeStatus::Existing, None), INK);
    }

    #[test]
    fn a_planned_connection_keeps_its_plan_color_under_a_selection() {
        let leaving = direction_of("a/one.rs", "b", "a");
        assert_eq!(leaving, Some(Direction::Outgoing));
        assert_eq!(edge_ink(INK, EdgeStatus::Severed, leaving), SEVERED);
        assert_eq!(edge_ink(INK, EdgeStatus::Drawn, leaving), DRAWN);
        assert_eq!(
            edge_ink(
                INK,
                EdgeStatus::PartiallySevered {
                    severed: 1,
                    total: 3
                },
                leaving
            ),
            DEPENDENCY,
            "a connection that mostly stays reads as the dependency it is, \
             and its red mark carries the rest"
        );
    }

    #[test]
    fn a_stroke_whose_connections_disagree_runs_no_way_at_all() {
        assert_eq!(
            agreed([Some(Direction::Outgoing), None]),
            Some(Direction::Outgoing),
            "a connection the selection ignores leaves the answer to the rest"
        );
        assert_eq!(
            agreed([Some(Direction::Outgoing), Some(Direction::Incoming)]),
            None
        );
        assert_eq!(agreed([None, None]), None);
    }

    #[test]
    fn the_lit_strokes_paint_after_the_boxes_while_a_selection_stands() {
        assert_eq!(
            lifted(
                &[Strength::Faded, Strength::Focused, Strength::Context],
                None,
                true
            ),
            vec![false, true, false],
            "the answer paints over the picture, and the rest stays under it"
        );
    }

    #[test]
    fn the_stroke_under_the_pointer_lifts_beside_the_lit_ones() {
        assert_eq!(
            lifted(&[Strength::Faded, Strength::Faded], Some(1), true),
            vec![false, true]
        );
    }

    #[test]
    fn nothing_lifts_while_nothing_is_selected() {
        assert_eq!(
            lifted(&[Strength::Focused, Strength::Focused], Some(0), false),
            vec![false, false],
            "with no question asked the strokes draw in one pass, under the boxes"
        );
    }

    /// A stroke in the busiest room the picture has: inside one top-level
    /// boundary, on a side it shares with a full crowd. Everything the
    /// reach and the crowd can hold back is held back from it.
    fn crowded(strength: Strength, asked_about: bool, selection_stands: bool) -> f32 {
        stroke_share(Scope::Intra, 16, strength, asked_about, selection_stands)
    }

    #[test]
    fn a_lit_stroke_paints_at_full_ink_while_a_selection_stands() {
        assert!(
            (crowded(Strength::Focused, false, true) - 1.0).abs() < 0.001,
            "the answer the reader asked for is not held back by the room \
             it runs in or the company it keeps"
        );
    }

    #[test]
    fn a_faded_stroke_keeps_its_crowd_under_the_same_selection() {
        let held_back = crowded(Strength::Faded, false, true);
        assert!(
            (held_back - INTRA * CROWD_INK * FADE).abs() < 0.001,
            "a stroke outside the answer still stands behind the strokes \
             that run alone: {held_back}"
        );
    }

    #[test]
    fn the_stroke_the_pointer_holds_keeps_all_of_its_ink() {
        assert!((crowded(Strength::Context, true, true) - CONTEXT).abs() < 0.001);
    }

    #[test]
    fn the_reach_and_the_crowd_speak_while_nothing_is_selected() {
        let alone = crowded(Strength::Focused, false, false);
        assert!(
            (alone - INTRA * CROWD_INK).abs() < 0.001,
            "with no question asked every stroke stands focused, and the \
             reach and the crowd are all that separates them: {alone}"
        );
    }

    #[test]
    fn a_stroke_that_runs_alone_keeps_all_of_its_ink() {
        assert!((crowd_ink(1) - 1.0).abs() < 0.001);
    }

    #[test]
    fn strokes_that_share_a_side_calm_down_as_they_gather() {
        let ink: Vec<f32> = [1, 4, 8, 16].into_iter().map(crowd_ink).collect();
        for pair in ink.windows(2) {
            assert!(pair[1] < pair[0], "more company, less ink: {ink:?}");
        }
        assert!(
            (ink[3] - CROWD_INK).abs() < 0.001,
            "a full side reaches the calmest the paint goes: {ink:?}"
        );
    }

    #[test]
    fn a_crowd_past_a_full_side_calms_no_further() {
        assert!((crowd_ink(40) - crowd_ink(16)).abs() < 0.001);
    }

    /// Everything one frame of the canvas reads about a picture, owned by
    /// the test so that a [`Content`] can borrow it as the shell's scene
    /// does.
    struct Picture {
        graph: ArchitectureGraph,
        layout: Layout,
        edges: Vec<EdgeVisual>,
        nodes: BTreeMap<ElementId, NodeStatus>,
        renames: Renames,
        counts: FileCounts,
        outline: Outline,
    }

    impl Picture {
        /// The picture of [`wired`] with a box for every boundary in it.
        fn wired() -> Self {
            Self::drawing(wired().1)
        }

        fn drawing(edges: Vec<Relation>) -> Self {
            let (graph, _) = wired();
            let (_, mut layout) = frame_of_leaves();
            layout.rects.insert(
                id("b"),
                Rect::from_min_size(pos2(400.0, 0.0), vec2(120.0, 60.0)),
            );
            layout.leaves.push(Nested {
                id: id("b"),
                depth: 0,
            });
            Self::of(graph, layout, edges)
        }

        /// A frame around a frame around two thin leaves. At [`INNER_BLURS`]
        /// the inner frame's leaves have blurred into a block of its own
        /// while the outer frame still shows the inner one; at [`ALL_BLURS`]
        /// the outer frame is one block.
        fn nested(edges: Vec<Relation>) -> Self {
            let mut graph = ArchitectureGraph::new();
            for element in ["a", "a/inner", "a/inner/one.rs", "a/inner/two.rs"] {
                add(&mut graph, element);
            }
            for (frame, inner) in [
                ("a", "a/inner"),
                ("a/inner", "a/inner/one.rs"),
                ("a/inner", "a/inner/two.rs"),
            ] {
                graph
                    .add_relation(Relation {
                        from: id(frame),
                        to: id(inner),
                        kind: RelationKind::Contains,
                    })
                    .unwrap();
            }
            let layout = Layout {
                rects: BTreeMap::from([
                    (
                        id("a"),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 200.0)),
                    ),
                    (
                        id("a/inner"),
                        Rect::from_min_max(pos2(14.0, 40.0), pos2(186.0, 186.0)),
                    ),
                    (
                        id("a/inner/one.rs"),
                        Rect::from_min_max(pos2(28.0, 80.0), pos2(128.0, 90.0)),
                    ),
                    (
                        id("a/inner/two.rs"),
                        Rect::from_min_max(pos2(28.0, 100.0), pos2(128.0, 110.0)),
                    ),
                ]),
                containers: vec![
                    Nested {
                        id: id("a"),
                        depth: 0,
                    },
                    Nested {
                        id: id("a/inner"),
                        depth: 1,
                    },
                ],
                leaves: vec![
                    Nested {
                        id: id("a/inner/one.rs"),
                        depth: 2,
                    },
                    Nested {
                        id: id("a/inner/two.rs"),
                        depth: 2,
                    },
                ],
            };
            Self::of(graph, layout, edges)
        }

        fn of(graph: ArchitectureGraph, layout: Layout, edges: Vec<Relation>) -> Self {
            Self {
                counts: FileCounts::of(&graph),
                outline: Outline::of(&layout),
                graph,
                layout,
                edges: edges
                    .into_iter()
                    .map(|relation| EdgeVisual {
                        relation,
                        status: EdgeStatus::Existing,
                        annotated: false,
                        weight: 1,
                    })
                    .collect(),
                nodes: BTreeMap::new(),
                renames: Renames::default(),
            }
        }

        /// The picture as the shell hands it over after `generation`
        /// rebuilds, with `selected` standing selected.
        fn at<'a>(&'a self, generation: u64, selected: Option<&'a ElementId>) -> Content<'a> {
            Content {
                generation,
                view: &self.graph,
                layout: &self.layout,
                world: world_bounds(&self.layout),
                edges: &self.edges,
                nodes: &self.nodes,
                renames: &self.renames,
                counts: &self.counts,
                selected_edge: None,
                selected_node: selected,
                focus: None,
                outline: &self.outline,
                draw_source: None,
            }
        }
    }

    /// A magnification at which every box of the fixture still reads, and
    /// one at which the frame's children have blurred past reading.
    const READS: f32 = 1.0;
    const BLURS: f32 = 0.2;

    fn vantage(scene: u64, zoom: f32) -> Vantage {
        Vantage { scene, zoom }
    }

    #[test]
    fn an_edge_from_a_box_to_the_frame_around_it_paints_without_failing() {
        let picture = Picture::drawing(vec![depends("a/one.rs", "a")]);
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        strokes.refresh(&picture.at(1, None), vantage(1, BLURS));
    }

    #[test]
    fn the_pointer_over_an_arrow_to_the_frame_around_its_box_catches_the_arrow() {
        let picture = Picture::drawing(vec![depends("a/one.rs", "a")]);
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        strokes.project(TSTransform::IDENTITY, Rect::EVERYTHING);

        let line = &strokes.drawn[0].screen;
        let near_the_head = line[line.len() - 3];
        assert!(
            targets(&picture.layout, &strokes.summary)
                .iter()
                .all(|(_, rect)| !rect.contains(near_the_head)),
            "no box answers the pointer where the arrow ends: {near_the_head:?}"
        );
        assert_eq!(
            nearest_curve(&strokes.drawn, near_the_head, TSTransform::IDENTITY),
            Some(0),
            "the arrow answers the pointer there"
        );
    }

    /// Magnifications of [`Picture::nested`]: one that blurs the inner
    /// frame's leaves alone, and one that blurs the outer frame whole.
    const INNER_BLURS: f32 = 0.5;
    const ALL_BLURS: f32 = 0.05;

    #[test]
    fn an_arrow_from_inside_a_summarized_block_to_the_frame_around_it_runs_from_the_block() {
        let picture = Picture::nested(vec![depends("a/inner/one.rs", "a")]);
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, INNER_BLURS));

        assert!(strokes.summary.hides(&id("a/inner/one.rs")));
        let stroke = &strokes.drawn[0];
        assert_eq!(
            stroke.bundle.from,
            id("a/inner"),
            "the block stands for the box the arrow leaves"
        );
        let route = stroke
            .route
            .as_ref()
            .expect("the block and the frame around it are placed");
        let points = route.path.points(CURVE_SEGMENTS);
        let block = picture.layout.rects[&id("a/inner")];
        let arrival = points[points.len() - 1];
        assert!(
            arrival.x.abs() < 0.1,
            "the arrowhead meets the wall of the frame around the block: {arrival:?}"
        );
        assert!(
            points
                .iter()
                .all(|point| !block.shrink(0.5).contains(*point)),
            "the arrow never runs across the block"
        );
    }

    #[test]
    fn an_arrow_from_inside_a_summarized_frame_to_that_frame_draws_nothing() {
        let picture = Picture::nested(vec![depends("a/inner/one.rs", "a")]);
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, ALL_BLURS));

        assert!(strokes.summary.block(&id("a")).is_some());
        assert!(
            strokes.drawn[0].route.is_none(),
            "the block stands for both ends, so no line points anywhere"
        );
        strokes.project(TSTransform::IDENTITY, Rect::EVERYTHING);
        assert_eq!(
            nearest_curve(&strokes.drawn, pos2(10.0, 10.0), TSTransform::IDENTITY),
            None
        );
    }

    #[test]
    fn a_picture_that_did_not_move_draws_the_strokes_it_drew_before() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        let routed = strokes.drawn.as_ptr();

        strokes.refresh(&picture.at(1, None), vantage(1, READS));

        assert!(
            !strokes.drawn.is_empty(),
            "the picture draws strokes at all"
        );
        assert_eq!(
            strokes.drawn.as_ptr(),
            routed,
            "the same scene at the same magnification is routed once"
        );
    }

    #[test]
    fn a_magnification_that_blurs_nothing_new_reroutes_nothing() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        let routed = strokes.drawn.as_ptr();

        strokes.refresh(&picture.at(1, None), vantage(1, READS * 0.9));

        assert_eq!(
            strokes.drawn.as_ptr(),
            routed,
            "a camera that moved without changing what stands for what leaves \
             the strokes where they run"
        );
    }

    #[test]
    fn a_magnification_that_blurs_a_frame_lands_its_strokes_on_the_block() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        assert_eq!(strokes.drawn[0].bundle.from, id("a/one.rs"));

        strokes.refresh(&picture.at(1, None), vantage(1, BLURS));

        assert!(strokes.summary.hides(&id("a/one.rs")));
        assert_eq!(
            strokes.drawn[0].bundle.from,
            id("a"),
            "an edge out of something hidden leaves the block that stands for it"
        );
    }

    #[test]
    fn a_selection_leaves_the_strokes_exactly_where_they_run() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        let routed = strokes.drawn.as_ptr();

        strokes.refresh(&picture.at(1, Some(&id("a"))), vantage(1, READS));

        assert_eq!(
            strokes.drawn.as_ptr(),
            routed,
            "a selection changes how strongly a stroke paints, never where it runs"
        );
    }

    #[test]
    fn a_rebuilt_scene_routes_its_strokes_anew() {
        let before = Picture::wired();
        let after = Picture::drawing(vec![depends("a/one.rs", "b")]);
        let mut strokes = Strokes::default();
        strokes.refresh(&before.at(1, None), vantage(1, READS));
        assert_eq!(strokes.drawn.len(), 3);

        strokes.refresh(&after.at(2, None), vantage(2, READS));

        assert_eq!(
            strokes.drawn.len(),
            1,
            "a new scene is a new picture, whatever the magnification"
        );
    }

    #[test]
    fn the_screen_line_of_a_stroke_is_its_world_line_in_front_of_the_camera() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        let camera =
            TSTransform::from_translation(vec2(30.0, -12.0)) * TSTransform::from_scaling(2.0);

        strokes.project(camera, Rect::EVERYTHING);

        let stroke = &strokes.drawn[0];
        let curve = stroke.curve.as_ref().expect("the stroke has a route");
        assert_eq!(stroke.screen.len(), curve.points.len());
        for (world, screen) in curve.points.iter().zip(&stroke.screen) {
            assert_eq!(*screen, camera.mul_pos(*world));
        }
    }

    #[test]
    fn placing_the_strokes_anew_writes_into_the_buffers_of_the_last_frame() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        strokes.project(TSTransform::from_scaling(1.0), Rect::EVERYTHING);
        let buffer = strokes.drawn[0].screen.as_ptr();

        strokes.project(TSTransform::from_scaling(3.0), Rect::EVERYTHING);

        assert_eq!(
            strokes.drawn[0].screen.as_ptr(),
            buffer,
            "a camera that moved allocates nothing: the points are overwritten"
        );
    }

    /// One stroke that runs along the given screen points and nothing else.
    fn stroke_along(points: Vec<Pos2>) -> DrawnEdge {
        DrawnEdge {
            bundle: Bundle {
                from: id("a/one.rs"),
                to: id("b"),
                members: vec![0],
                lead: 0,
                weight: 1,
            },
            route: None,
            curve: Some(Curve {
                bounds: Rect::from_points(&points),
                points: points.clone(),
            }),
            screen: points,
        }
    }

    #[test]
    fn the_pointer_catches_a_diagonal_stroke_beside_its_middle() {
        let strokes = vec![stroke_along(vec![
            pos2(0.0, 0.0),
            pos2(50.0, 50.0),
            pos2(100.0, 100.0),
        ])];

        assert_eq!(
            nearest_curve(&strokes, pos2(52.0, 50.0), TSTransform::IDENTITY),
            Some(0),
            "a run across its own box is caught beside the line, not beside the box"
        );
        assert_eq!(
            nearest_curve(&strokes, pos2(95.0, 5.0), TSTransform::IDENTITY),
            None,
            "the far corner of the box is nowhere near the line that crosses it"
        );
    }

    #[test]
    fn no_stroke_within_reach_of_the_pointer_is_ruled_out_by_its_box() {
        let bounds = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 40.0));
        for beside in [
            pos2(100.0 - EDGE_REACH, 120.0),
            pos2(300.0 + EDGE_REACH, 120.0),
            pos2(200.0, 100.0 - EDGE_REACH),
            pos2(200.0, 140.0 + EDGE_REACH),
            pos2(200.0, 120.0),
        ] {
            assert!(
                within_reach(bounds, beside),
                "a line touching {bounds:?} may run within reach of {beside:?}"
            );
        }
        assert!(
            !within_reach(bounds, pos2(100.0 - EDGE_REACH - 1.0, 120.0)),
            "past the reach no point of the box can be caught"
        );
    }

    /// A canvas of the usual size, at the origin.
    const CANVAS: Rect = Rect {
        min: Pos2 { x: 0.0, y: 0.0 },
        max: Pos2 { x: 800.0, y: 600.0 },
    };

    #[test]
    fn every_mark_that_meets_the_canvas_is_painted() {
        for meeting in [
            Rect::from_min_size(pos2(-40.0, 300.0), vec2(60.0, 20.0)),
            Rect::from_min_size(pos2(780.0, 590.0), vec2(100.0, 100.0)),
            Rect::from_min_size(pos2(400.0, -20.0), vec2(40.0, 40.0)),
            Rect::from_min_size(pos2(-1000.0, -1000.0), vec2(4000.0, 4000.0)),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 0.0)),
        ] {
            assert!(
                on_screen(meeting, CANVAS),
                "{meeting:?} puts ink on the canvas"
            );
        }
    }

    #[test]
    fn a_mark_just_off_the_canvas_still_paints_the_ink_it_hangs_over_the_edge() {
        assert!(
            on_screen(
                Rect::from_min_size(pos2(-10.0, 300.0), vec2(5.0, 20.0)),
                CANVAS
            ),
            "a box past the edge still strokes a border the reader sees"
        );
    }

    #[test]
    fn a_mark_far_from_the_canvas_is_never_built() {
        assert!(!on_screen(
            Rect::from_min_size(pos2(-500.0, 300.0), vec2(100.0, 20.0)),
            CANVAS
        ));
        assert!(!on_screen(
            Rect::from_min_size(pos2(200.0, 900.0), vec2(100.0, 20.0)),
            CANVAS
        ));
    }

    /// A line that zigzags in and out of [`CANVAS`] across its corners.
    fn zigzag() -> Vec<Pos2> {
        vec![
            pos2(-900.0, 10.0),
            pos2(50.0, 40.0),
            pos2(120.0, -300.0),
            pos2(430.0, 350.0),
            pos2(790.0, 1200.0),
            pos2(2600.0, 590.0),
        ]
    }

    /// The pieces of a dashed line long enough to see.
    fn visible(pieces: impl IntoIterator<Item = [Pos2; 2]>) -> Vec<[Pos2; 2]> {
        pieces
            .into_iter()
            .filter(|[from, to]| (*to - *from).length() > 0.001)
            .collect()
    }

    #[test]
    fn a_dashed_stroke_crossing_the_edge_of_the_canvas_keeps_its_dash_phase() {
        let whole: Vec<[Pos2; 2]> = Shape::dashed_line(&zigzag(), Stroke::new(1.0, INK), 8.0, 5.0)
            .into_iter()
            .map(|shape| match shape {
                Shape::LineSegment { points, .. } => points,
                other => panic!("a dash is a line segment: {other:?}"),
            })
            .filter(|[from, to]| crossing(*from, *to, CANVAS).is_some())
            .collect();

        let clipped = visible(dashes(&zigzag(), 8.0, 5.0, CANVAS));

        let whole = visible(whole);
        assert!(whole.len() > 50, "the line dashes across the canvas");
        assert_eq!(
            clipped.len(),
            whole.len(),
            "every dash on the canvas is built"
        );
        for (built, seen) in clipped.iter().zip(&whole) {
            for (built, seen) in built.iter().zip(seen) {
                assert!(
                    (*built - *seen).length() < 0.01,
                    "a dash lies where the whole line puts it: {built:?} against {seen:?}"
                );
            }
        }
    }

    #[test]
    fn a_dashed_stroke_builds_no_dash_beside_the_canvas() {
        let length: f32 = zigzag()
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).length())
            .sum();
        let inside: f32 = zigzag()
            .windows(2)
            .filter_map(|pair| {
                crossing(pair[0], pair[1], CANVAS)
                    .map(|(enter, exit)| (exit - enter) * (pair[1] - pair[0]).length())
            })
            .sum();
        assert!(
            inside * 3.0 < length,
            "most of the line lies beside the canvas"
        );

        let built = dashes(&zigzag(), 8.0, 5.0, CANVAS).len();

        // One dash per period of the line on the canvas, and on each segment
        // at most one more, cut by the canvas edge or by a corner, at each
        // of its ends.
        let segments = f32::from(u16::try_from(zigzag().len() - 1).unwrap());
        let bound = inside / 13.0 + 2.0 * segments + 1.0;
        assert!(
            f32::from(u16::try_from(built).unwrap()) < bound,
            "{built} dashes built for {inside} pixels on the canvas"
        );
    }

    #[test]
    fn a_segment_beside_the_canvas_crosses_none_of_it() {
        assert_eq!(
            crossing(pos2(-50.0, -10.0), pos2(900.0, -10.0), CANVAS),
            None
        );
        assert_eq!(
            crossing(pos2(-100.0, 300.0), pos2(900.0, 300.0), CANVAS),
            Some((0.1, 0.9))
        );
    }

    #[test]
    fn a_stroke_carries_a_screen_line_only_while_it_reaches_the_canvas() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        let away = TSTransform::from_translation(vec2(-5000.0, 0.0));

        strokes.project(away, CANVAS);
        assert!(strokes.shown.is_empty());
        assert!(
            strokes.drawn.iter().all(|stroke| stroke.screen.is_empty()),
            "a camera turned away places no line"
        );

        strokes.project(TSTransform::IDENTITY, CANVAS);
        assert_eq!(
            strokes.shown,
            vec![0, 1, 2],
            "the camera brings them all back"
        );
        assert!(strokes.drawn.iter().all(|stroke| !stroke.screen.is_empty()));

        strokes.project(away, CANVAS);
        assert!(
            strokes.drawn.iter().all(|stroke| stroke.screen.is_empty()),
            "a camera that turns away again leaves no line of the last frame behind"
        );
    }

    #[test]
    fn the_pointer_finds_what_the_magnification_shows_as_it_blurs_and_clears() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        let ids = |strokes: &Strokes| -> Vec<ElementId> {
            strokes.targets.iter().map(|(id, _)| id.clone()).collect()
        };
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        assert_eq!(
            ids(&strokes),
            vec![id("a"), id("a/one.rs"), id("a/two.rs"), id("b")]
        );

        strokes.refresh(&picture.at(1, None), vantage(1, BLURS));
        assert_eq!(
            ids(&strokes),
            vec![id("a"), id("b")],
            "the block alone answers for what it hides"
        );
        assert_eq!(strokes.targets[0].1, picture.layout.rects[&id("a")]);

        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        assert_eq!(
            ids(&strokes),
            vec![id("a"), id("a/one.rs"), id("a/two.rs"), id("b")],
            "closing in again gives the pointer the parts back"
        );
        assert_eq!(
            strokes.targets[0].1,
            header_of(picture.layout.rects[&id("a")])
        );
    }

    #[test]
    fn the_pointer_finds_the_boxes_of_a_rebuilt_scene() {
        let before = Picture::wired();
        let mut after = Picture::wired();
        after.layout.rects.insert(
            id("b"),
            Rect::from_min_size(pos2(600.0, 0.0), vec2(120.0, 60.0)),
        );
        let mut strokes = Strokes::default();
        strokes.refresh(&before.at(1, None), vantage(1, READS));

        strokes.refresh(&after.at(2, None), vantage(2, READS));

        assert_eq!(
            strokes.targets[3],
            (id("b"), after.layout.rects[&id("b")]),
            "the pointer finds a box where the new scene put it"
        );
    }

    /// How strongly each stroke of `strokes` paints, by the pair it joins,
    /// with `hovered` under the pointer.
    fn emphasis_of(
        picture: &Picture,
        strokes: &Strokes,
        focus: Option<&Focus>,
        hovered: Option<usize>,
    ) -> Vec<(ElementId, ElementId, Strength, bool)> {
        let emphasis = Emphasis::of(focus, &picture.at(1, None), strokes, hovered);
        strokes
            .shown
            .iter()
            .enumerate()
            .map(|(place, index)| {
                let bundle = &strokes.drawn[*index].bundle;
                (
                    bundle.from.clone(),
                    bundle.to.clone(),
                    emphasis.strengths[place],
                    emphasis.lifted[place],
                )
            })
            .collect()
    }

    #[test]
    fn the_strokes_a_selection_lights_follow_the_selection() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        strokes.project(TSTransform::IDENTITY, CANVAS);
        let relations: Vec<Relation> = picture
            .edges
            .iter()
            .map(|edge| edge.relation.clone())
            .collect();
        let lit = |selected: &str| {
            let selection = id(selected);
            let focus = focus_of(&picture.graph, &relations, Selected::Node(&selection));
            emphasis_of(&picture, &strokes, Some(&focus), None)
                .into_iter()
                .filter(|(_, _, strength, lifted)| *strength == Strength::Focused && *lifted)
                .map(|(from, to, _, _)| (from, to))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            lit("b"),
            vec![(id("a/one.rs"), id("b")), (id("b"), id("a/two.rs"))]
        );
        assert_eq!(
            lit("a/one.rs"),
            vec![(id("a/one.rs"), id("b")), (id("a/one.rs"), id("a/two.rs"))],
            "another selection lights the strokes it reaches instead"
        );
        assert!(
            emphasis_of(&picture, &strokes, None, None)
                .iter()
                .all(|(_, _, strength, lifted)| *strength == Strength::Focused && !lifted),
            "letting go of the selection lowers every stroke back under the boxes"
        );
    }

    #[test]
    fn the_stroke_under_the_pointer_lifts_while_others_lie_beside_the_canvas() {
        let picture = Picture::wired();
        let mut strokes = Strokes::default();
        strokes.refresh(&picture.at(1, None), vantage(1, READS));
        strokes.project(
            TSTransform::IDENTITY,
            Rect::from_min_max(pos2(380.0, 0.0), pos2(1200.0, 600.0)),
        );
        assert_eq!(
            strokes.shown,
            vec![0, 1],
            "the stroke inside the frame lies beside this canvas"
        );
        let relations: Vec<Relation> = picture
            .edges
            .iter()
            .map(|edge| edge.relation.clone())
            .collect();
        let selection = id("a/two.rs");
        let focus = focus_of(&picture.graph, &relations, Selected::Node(&selection));

        let lifted: Vec<bool> = emphasis_of(&picture, &strokes, Some(&focus), Some(0))
            .into_iter()
            .map(|(_, _, _, lifted)| lifted)
            .collect();

        assert_eq!(
            lifted,
            vec![true, true],
            "the faded stroke under the pointer lifts beside the lit one"
        );
    }

    /// Runs one frame of the canvas over `picture` at `time` seconds.
    fn frame(
        context: &egui::Context,
        picture: &Picture,
        camera: &mut Camera,
        strokes: &mut Strokes,
        time: f64,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(CANVAS),
            time: Some(time),
            ..Default::default()
        };
        let _ = context.run_ui(input, |ui| {
            show(ui, &picture.at(1, None), camera, strokes);
        });
    }

    #[test]
    fn a_camera_in_flight_shows_the_picture_it_lands_on() {
        let picture = Picture::wired();
        let context = egui::Context::default();
        let mut camera = Camera::default();
        let mut strokes = Strokes::default();
        frame(&context, &picture, &mut camera, &mut strokes, 0.0);
        assert!(strokes.summary.block(&id("a")).is_none());
        let start = camera.now().expect("the first frame fits the picture");

        camera.fly(TSTransform::from_scaling(BLURS));
        frame(&context, &picture, &mut camera, &mut strokes, 0.1);

        assert_eq!(
            camera.now(),
            Some(start),
            "the journey has only begun, at the magnification it left"
        );
        assert!(
            strokes.summary.block(&id("a")).is_some(),
            "the frame blurs as it will once the camera lands"
        );

        frame(&context, &picture, &mut camera, &mut strokes, 2.0);
        assert_eq!(camera.now(), Some(TSTransform::from_scaling(BLURS)));
        assert!(strokes.summary.block(&id("a")).is_some());
    }
}
