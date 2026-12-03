//! Spatial arrangement of a boundary view.
//!
//! Dependencies read along a flow that turns with each nesting level: the
//! canvas reads left to right, the contents of a top-level boundary top to
//! bottom, the contents of a frame inside one left to right again. One
//! direction alone would grow the picture into a long horizontal sprawl
//! whose edges all travel the same way and overlap; turning the flow lets
//! the picture grow in both directions.
//!
//! A frame shows its children in two blocks along its flow: first its
//! files (or, in a file, its declarations), then its subdirectories. Within
//! each block the children form dependency bands: every dependency between
//! two children of one block, however deep its endpoints nest, lifts to
//! those children, and a child's dependency sits in the band past it. A
//! dependency between a file and a subdirectory decides nothing about
//! position. Within a band, boxes stand in order of name, whatever the case
//! of the letters. A band with more members than the block's wrap limit
//! splits into adjacent runs; runs advance along the flow and their members
//! stand side by side across it. The files form a table whose columns
//! every run shares; the subdirectories pack each run by their own sizes.
//!
//! Nothing inside a frame is centred: every run starts at the start of the
//! content, so a box that grows moves only what stands after it. A lone
//! top-level box stands at the origin. Several top-level boxes form
//! columns: a boundary sits one column past the boundaries that depend on
//! it, and within a column boundaries order by the average position of
//! their dependency partners, which keeps edges short and crossings few.
//!
//! A leaf's box grows with the number of concepts the full graph places
//! inside it, so a busy boundary reads as a big one.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use cutaway_architecture::{ArchitectureGraph, Element, ElementId, ElementKind, RelationKind};
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};

use crate::canvas::{
    FILE_COUNT_CLEARANCE, FILE_COUNT_SIZE, LABEL_SIZE, MARK_CLEARANCE, MARK_SIZE, MARK_SPACING,
};
use crate::label::{FileCount, Label, Labels, MarkTag, Renames};

/// The height of the smallest box a leaf ever gets: room for one label and
/// the space around it.
pub(crate) const NODE_HEIGHT: f32 = 30.0;
const PADDING: f32 = 14.0;
pub(crate) const HEADER: f32 = 26.0;
const GAP: f32 = 16.0;
const COLUMN_GAP: f32 = 110.0;
const ROW_GAP: f32 = 40.0;
/// The gap between dependency bands inside a frame, and between its two
/// blocks: tighter than the root [`COLUMN_GAP`], but wide enough for the
/// arrows crossing it to read.
const BAND_GAP: f32 = 48.0;
/// The gap between band members standing shoulder to shoulder when the
/// flow runs downward. Boxes are wider than tall, so across a downward
/// flow they read apart with less air than stacked rows need, while their
/// top and bottom edges still carry the arrows undisturbed.
const SIDE_GAP: f32 = 24.0;
/// Box growth in points per square root of the contained concept count:
/// the box area, not its edge length, tracks the content.
const WEIGHT_GROWTH: f32 = 7.0;
/// The width a character of a name takes at [`LABEL_SIZE`], generous enough
/// that a name measured by its character count never outruns its box. A
/// mark label's characters take the same share of its own size.
const ADVANCE: f32 = 7.4;
/// Barycenter passes over the columns; a handful settles the order.
const ORDERING_SWEEPS: usize = 4;
/// The fewest members a run inside a frame holds before its band may
/// wrap: a short list reads as a list, and wrapping it gains nothing.
const STACK_LIMIT: usize = 3;

/// The direction dependencies read along at one nesting level. The flow
/// turns as frames nest, so a deep picture spreads over both screen
/// directions instead of sprawling along one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Rightward,
    Downward,
}

impl Flow {
    /// The flow inside a frame this deep. The canvas reads rightward, so
    /// the contents of a top-level frame read downward, and every further
    /// level turns again.
    fn at(depth: usize) -> Self {
        if depth.is_multiple_of(2) {
            Self::Downward
        } else {
            Self::Rightward
        }
    }

    /// The extent of a box along the flow.
    fn along(self, size: Vec2) -> f32 {
        match self {
            Self::Rightward => size.x,
            Self::Downward => size.y,
        }
    }

    /// The extent of a box across the flow.
    fn across(self, size: Vec2) -> f32 {
        match self {
            Self::Rightward => size.y,
            Self::Downward => size.x,
        }
    }

    /// A vector from its along-flow and across-flow parts.
    fn compose(self, along: f32, across: f32) -> Vec2 {
        match self {
            Self::Rightward => vec2(along, across),
            Self::Downward => vec2(across, along),
        }
    }

    /// The gap between the members of one run. A rightward flow stacks its
    /// runs downward and rows of boxes need [`ROW_GAP`] of air; a downward
    /// flow lays boxes on their wide side, where [`SIDE_GAP`] reads apart.
    fn shoulder_gap(self) -> f32 {
        match self {
            Self::Rightward => ROW_GAP,
            Self::Downward => SIDE_GAP,
        }
    }
}

pub struct Layout {
    pub rects: BTreeMap<ElementId, Rect>,
    /// Boundaries with children, outermost first: paint these as boxes.
    pub containers: Vec<Nested>,
    /// Boundaries without children: paint these as nodes.
    pub leaves: Vec<Nested>,
}

/// A boundary on the canvas, and how deep it nests. A boundary on the
/// canvas itself has depth zero; every boundary inside a frame counts one
/// more than the frame. The canvas shades frames by depth, so nested
/// frames never share a shade.
pub struct Nested {
    pub id: ElementId,
    pub depth: usize,
}

/// The number of concepts each element transitively contains in the full
/// graph. Sizing uses this, not the boundary view: a rolled-up boundary
/// still answers for everything hidden inside it.
pub fn concept_weights(graph: &ArchitectureGraph) -> BTreeMap<ElementId, usize> {
    sum_beneath(graph, |_| 1)
}

/// The number of files beneath each element of a graph by containment, at
/// any depth: what opening a closed directory would reveal. A declaration
/// is no file, so a file has none beneath it.
#[derive(Debug, Default)]
pub(crate) struct FileCounts(BTreeMap<ElementId, usize>);

impl FileCounts {
    pub(crate) fn of(graph: &ArchitectureGraph) -> Self {
        Self(sum_beneath(graph, |element| {
            usize::from(element.kind() == ElementKind::File)
        }))
    }

    /// The files beneath an element, or nothing for an element the graph
    /// these counts were taken from does not hold.
    pub(crate) fn beneath(&self, id: &ElementId) -> Option<usize> {
        self.0.get(id).copied()
    }
}

/// What each element of a graph holds beneath it by containment, at any
/// depth: the sum of `worth` over every element inside it, in one walk.
fn sum_beneath(
    graph: &ArchitectureGraph,
    worth: impl Fn(&Element) -> usize,
) -> BTreeMap<ElementId, usize> {
    fn sum(
        id: &ElementId,
        graph: &ArchitectureGraph,
        worth: &impl Fn(&Element) -> usize,
        memo: &mut BTreeMap<ElementId, usize>,
    ) -> usize {
        if let Some(existing) = memo.get(id) {
            return *existing;
        }
        let total = graph
            .contents_of(id)
            .map(|child| {
                let own = graph.element(child).map_or(0, worth);
                own + sum(child, graph, worth, memo)
            })
            .sum();
        memo.insert(id.clone(), total);
        total
    }

    let mut memo = BTreeMap::new();
    graph
        .elements()
        .map(|element| {
            let total = sum(&element.id, graph, &worth, &mut memo);
            (element.id.clone(), total)
        })
        .collect()
}

pub fn compute(
    view: &ArchitectureGraph,
    weights: &BTreeMap<ElementId, usize>,
    counts: &FileCounts,
    renames: &Renames,
) -> Layout {
    let roots: BTreeSet<ElementId> = view
        .elements()
        .map(|e| e.id.clone())
        .filter(|id| view.container_of(id).is_none())
        .collect();

    let LiftedDependencies {
        roots: root_edges,
        mut inside,
    } = LiftedDependencies::of(view);
    let root_layers = layers(&roots, &root_edges);

    let mut grouped: BTreeMap<usize, Vec<ElementId>> = BTreeMap::new();
    for root in &roots {
        grouped
            .entry(root_layers[root])
            .or_default()
            .push(root.clone());
    }
    let mut columns: Vec<Vec<ElementId>> = grouped.into_values().collect();
    reduce_crossings(&mut columns, &root_edges);

    let blocks: BTreeMap<ElementId, Blocks> = view
        .elements()
        .map(|element| &element.id)
        .filter(|id| view.contents_of(id).next().is_some())
        .map(|frame| {
            let lifted = inside.remove(frame).unwrap_or_default();
            (frame.clone(), Blocks::of(view, frame, &lifted))
        })
        .collect();

    // A box must fit the label the canvas writes on it, glyph, shortened
    // name, the plan's rename, the file count and the row of mark labels
    // included, so both read the label from the same place.
    let sizing = Sizing {
        labels: Labels::renaming(view, renames).counting(counts),
        weights,
    };

    arrange(&columns, &blocks, &sizing)
}

/// Dependencies lifted to one set of siblings, each pair once and in order
/// of the siblings' ids. Every cut that draws the siblings and differs only
/// in what is open lifts the same pairs, so what is built from them is the
/// same in every such cut.
type Lifted = BTreeSet<(ElementId, ElementId)>;

/// Every dependency of the view lifted to the one set of siblings it
/// orders: each end becomes its ancestor-or-self among the children of the
/// deepest frame holding both ends, or among the roots when no frame holds
/// both. A frame further out holds both ends inside one of its children,
/// and a frame further in holds only one end, so the dependency orders the
/// children of no other frame. A dependency between an element and its own
/// descendant orders nothing. An edge between deeply nested descendants
/// thus still orders the frames that enclose them.
struct LiftedDependencies {
    roots: Lifted,
    inside: BTreeMap<ElementId, Lifted>,
}

impl LiftedDependencies {
    fn of(view: &ArchitectureGraph) -> Self {
        let nesting = Nesting::of(view);
        let place = |id: &ElementId| {
            nesting
                .place(id)
                .expect("every dependency of the view joins two of its elements")
        };
        // Places order as their ids, so the partings sort into the order of
        // the sets they fill, each set's pairs together and in id order.
        let mut partings: Vec<Parting> = view
            .relations()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .filter_map(|relation| nesting.parting(place(&relation.from), place(&relation.to)))
            .collect();
        partings.sort_unstable();
        partings.dedup();

        let pairs = |partings: &[Parting]| -> Lifted {
            partings
                .iter()
                .map(|parting| {
                    (
                        nesting.id(parting.from).clone(),
                        nesting.id(parting.to).clone(),
                    )
                })
                .collect()
        };
        let mut lifted = Self {
            roots: Lifted::new(),
            inside: BTreeMap::new(),
        };
        for group in partings.chunk_by(|a, b| a.frame == b.frame) {
            match group[0].frame {
                None => lifted.roots = pairs(group),
                Some(frame) => {
                    lifted
                        .inside
                        .insert(nesting.id(frame).clone(), pairs(group));
                }
            }
        }
        lifted
    }
}

/// Where every element of a view stands among the frames around it: its
/// container, how deep it nests and the outermost frame around it. One walk
/// over the view answers for every element, so a question about the frames
/// of two elements climbs a table of places instead of the view.
pub(crate) struct Nesting<'a> {
    /// Every element of the view in id order; an element's place is its
    /// index here.
    ids: Vec<&'a ElementId>,
    places: HashMap<&'a ElementId, Place>,
    /// The frame directly around each place.
    containers: Vec<Option<Place>>,
    /// How many frames hold each place.
    depths: Vec<usize>,
    /// The outermost frame around each place, the place itself while nothing
    /// holds it.
    roots: Vec<Place>,
}

/// One element's place in a [`Nesting`]. Places order as the ids of their
/// elements do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place(usize);

/// Two elements apart, neither holding the other, seen from the deepest
/// frame holding both: the two children of that frame that hold one each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Parting {
    /// The deepest frame holding both, or None when no frame does and the
    /// two children are roots of the view.
    frame: Option<Place>,
    from: Place,
    to: Place,
}

impl<'a> Nesting<'a> {
    pub(crate) fn of(view: &'a ArchitectureGraph) -> Self {
        let ids: Vec<&ElementId> = view.elements().map(|element| &element.id).collect();
        let places: HashMap<&ElementId, Place> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, Place(index)))
            .collect();
        let containers: Vec<Option<Place>> = ids
            .iter()
            .map(|id| view.container_of(id).map(|container| places[container]))
            .collect();

        // Each element climbs only until it meets an element already
        // reckoned, so every element is climbed through once.
        let mut reckoned: Vec<Option<(usize, Place)>> = vec![None; ids.len()];
        let mut climbed: Vec<Place> = Vec::new();
        for start in 0..ids.len() {
            let mut at = Some(Place(start));
            let mut known = None;
            while let Some(place) = at {
                if let Some(depth_and_root) = reckoned[place.0] {
                    known = Some(depth_and_root);
                    break;
                }
                climbed.push(place);
                at = containers[place.0];
            }
            let (mut depth, root) = match known {
                Some((depth, root)) => (depth + 1, root),
                None => (0, *climbed.last().expect("the walk starts at an element")),
            };
            for place in climbed.drain(..).rev() {
                reckoned[place.0] = Some((depth, root));
                depth += 1;
            }
        }
        let (depths, roots) = reckoned
            .into_iter()
            .map(|depth_and_root| depth_and_root.expect("every element is reckoned"))
            .unzip();

        Self {
            ids,
            places,
            containers,
            depths,
            roots,
        }
    }

    /// The place of an element of the view; None for an element the view
    /// does not hold.
    pub(crate) fn place(&self, id: &ElementId) -> Option<Place> {
        self.places.get(id).copied()
    }

    pub(crate) fn id(&self, place: Place) -> &'a ElementId {
        self.ids[place.0]
    }

    /// The outermost frame around the element, which is the element itself
    /// while nothing holds it.
    pub(crate) fn root(&self, place: Place) -> Place {
        self.roots[place.0]
    }

    /// Whether `outer` holds `inner`, directly or at any depth.
    pub(crate) fn encloses(&self, outer: Place, inner: Place) -> bool {
        let (outer_depth, inner_depth) = (self.depths[outer.0], self.depths[inner.0]);
        outer_depth < inner_depth && self.climb(inner, inner_depth - outer_depth) == outer
    }

    /// Where two elements part, or None when they are one element or one
    /// holds the other.
    fn parting(&self, from: Place, to: Place) -> Option<Parting> {
        let (from_depth, to_depth) = (self.depths[from.0], self.depths[to.0]);
        let mut from = self.climb(from, from_depth.saturating_sub(to_depth));
        let mut to = self.climb(to, to_depth.saturating_sub(from_depth));
        if from == to {
            return None;
        }
        // At equal depth the two lines reach the roots together: while their
        // frames differ, each of them still has one.
        while self.containers[from.0] != self.containers[to.0] {
            from = self.climb(from, 1);
            to = self.climb(to, 1);
        }
        Some(Parting {
            frame: self.containers[from.0],
            from,
            to,
        })
    }

    /// The frame `steps` levels out from the element.
    fn climb(&self, mut place: Place, steps: usize) -> Place {
        for _ in 0..steps {
            place =
                self.containers[place.0].expect("an element nests at least as deep as it climbs");
        }
        place
    }
}

/// What the size of a box rests on: the label the canvas writes on it and
/// the number of concepts it holds in the full graph.
struct Sizing<'a> {
    labels: Labels<'a>,
    weights: &'a BTreeMap<ElementId, usize>,
}

impl Sizing<'_> {
    /// The width of the label the canvas writes on the box as it is drawn.
    fn label(&self, id: &ElementId) -> f32 {
        label_extent(&self.labels.label(id))
    }

    /// The size of the box drawn closed: room for the label a closed box
    /// writes, and growth with the concepts it holds. A leaf has exactly
    /// this size, and a table sizes its columns by it whether the box is
    /// open now or not.
    fn closed(&self, id: &ElementId) -> Vec2 {
        let label = self.labels.closed(id);
        let growth = growth_of(self.weights.get(id).copied().unwrap_or(0));
        vec2(label_extent(&label) + growth, NODE_HEIGHT + growth * 0.6)
    }
}

fn arrange(
    columns: &[Vec<ElementId>],
    blocks: &BTreeMap<ElementId, Blocks>,
    sizing: &Sizing,
) -> Layout {
    let mut measures = Measures::default();
    for root in columns.iter().flatten() {
        measure(root, 0, blocks, sizing, &mut measures);
    }

    let mut layout = Layout {
        rects: BTreeMap::new(),
        containers: Vec::new(),
        leaves: Vec::new(),
    };
    let roots: Vec<&ElementId> = columns.iter().flatten().collect();
    if let [root] = roots.as_slice() {
        // A lone box stands at the origin, so growing a box inside it moves
        // only what stands after it.
        place(root, Pos2::ZERO, 0, &measures, &mut layout);
        return layout;
    }
    let sizes = &measures.sizes;
    let mut x = 0.0;
    for column in columns {
        let width = column.iter().map(|id| sizes[id].x).fold(0.0_f32, f32::max);
        let height: f32 = column.iter().map(|id| sizes[id].y + ROW_GAP).sum::<f32>() - ROW_GAP;
        // Columns center on a shared axis so edges cross the gap squarely.
        let mut y = -height / 2.0;
        for root in column {
            place(root, pos2(x, y), 0, &measures, &mut layout);
            y += sizes[root].y + ROW_GAP;
        }
        x += width + COLUMN_GAP;
    }
    layout
}

/// What one arrangement pass measured: the extent of every box, and the
/// arrangement of every container's content. An element is a container
/// exactly when it has an arrangement.
#[derive(Default)]
struct Measures {
    sizes: BTreeMap<ElementId, Vec2>,
    arrangements: BTreeMap<ElementId, Arrangement>,
}

/// The content of a frame: where each child sits relative to the
/// content's top left, in the order the children are placed, and the
/// extent the children cover together.
struct Arrangement {
    offsets: Vec<(ElementId, Vec2)>,
    extent: Vec2,
}

impl Arrangement {
    /// The two blocks of a frame one after the other along its flow, the
    /// files first, a band gap between them when both hold anything.
    fn stacked(files: Packed, subdirectories: Packed, flow: Flow) -> Self {
        let gap = if files.offsets.is_empty() || subdirectories.offsets.is_empty() {
            0.0
        } else {
            BAND_GAP
        };
        let start = flow.along(files.extent) + gap;
        let shift = flow.compose(start, 0.0);
        let offsets = files
            .offsets
            .into_iter()
            .chain(
                subdirectories
                    .offsets
                    .into_iter()
                    .map(|(id, offset)| (id, offset + shift)),
            )
            .collect();
        let breadth = flow
            .across(files.extent)
            .max(flow.across(subdirectories.extent));
        Self {
            offsets,
            extent: flow.compose(start + flow.along(subdirectories.extent), breadth),
        }
    }
}

fn measure(
    id: &ElementId,
    depth: usize,
    blocks: &BTreeMap<ElementId, Blocks>,
    sizing: &Sizing,
    measures: &mut Measures,
) -> Vec2 {
    let size = match blocks.get(id) {
        None => sizing.closed(id),
        Some(inner) => {
            let flow = Flow::at(depth);
            let mut sized = |bands: &[Vec<ElementId>]| -> Vec<Vec<Member>> {
                bands
                    .iter()
                    .map(|band| {
                        band.iter()
                            .map(|child| Member {
                                id: child.clone(),
                                size: measure(child, depth + 1, blocks, sizing, measures),
                            })
                            .collect()
                    })
                    .collect()
            };
            let files = sized(&inner.files);
            let subdirectories = sized(&inner.subdirectories);

            let file_runs = runs(&files, flow);
            let columns = Slots::table(&file_runs, |child| sizing.closed(child), flow);
            let arrangement = Arrangement::stacked(
                pack(&file_runs, &columns, flow),
                pack(&runs(&subdirectories, flow), &Slots::Unshared, flow),
                flow,
            );
            let size = framed(arrangement.extent, sizing.label(id));
            measures.arrangements.insert(id.clone(), arrangement);
            size
        }
    };
    measures.sizes.insert(id.clone(), size);
    size
}

fn place(id: &ElementId, origin: Pos2, depth: usize, measures: &Measures, layout: &mut Layout) {
    layout
        .rects
        .insert(id.clone(), Rect::from_min_size(origin, measures.sizes[id]));
    let nested = Nested {
        id: id.clone(),
        depth,
    };
    match measures.arrangements.get(id) {
        None => layout.leaves.push(nested),
        Some(arrangement) => {
            layout.containers.push(nested);
            let content = pos2(origin.x + PADDING, origin.y + HEADER + PADDING);
            for (child, offset) in &arrangement.offsets {
                place(child, content + *offset, depth + 1, measures, layout);
            }
        }
    }
}

/// A child of a frame with the size it was measured at.
struct Member {
    id: ElementId,
    size: Vec2,
}

/// A stretch of at most the wrap limit of one band's members, standing side
/// by side across the flow. The run remembers its band, so the gap to the
/// previous run tells wrapping apart from layering.
struct Run<'a> {
    band: usize,
    members: &'a [Member],
}

/// The bands of one block wrapped into runs, in reading order. The wrap
/// limit reads only the block's member count and the flow, never a size,
/// so opening or closing a box never moves another box into another run.
fn runs(bands: &[Vec<Member>], flow: Flow) -> Vec<Run<'_>> {
    let limit = wrap_limit(bands.iter().map(Vec::len).sum(), flow);
    bands
        .iter()
        .enumerate()
        .flat_map(|(band, members)| {
            members
                .chunks(limit)
                .map(move |members| Run { band, members })
        })
        .collect()
}

/// Where each slot of a run may start across the flow.
enum Slots {
    /// Every run shares the slots: slot k starts past the widest closed box
    /// among the k-th members of all runs. Closed sizes set the columns, so
    /// an open box pushes only what stands after it in its own run, and
    /// never shifts a box of another run sideways.
    Table(Vec<f32>),
    /// The runs share nothing: each member starts where the one before it
    /// in its run ends.
    Unshared,
}

impl Slots {
    fn table(runs: &[Run], closed: impl Fn(&ElementId) -> Vec2, flow: Flow) -> Self {
        let slots = runs.iter().map(|run| run.members.len()).max().unwrap_or(0);
        let mut starts = Vec::with_capacity(slots);
        let mut start = 0.0_f32;
        for slot in 0..slots {
            starts.push(start);
            let widest = runs
                .iter()
                .filter_map(|run| run.members.get(slot))
                .map(|member| flow.across(closed(&member.id)))
                .fold(0.0_f32, f32::max);
            start += widest + flow.shoulder_gap();
        }
        Self::Table(starts)
    }

    fn start(&self, slot: usize) -> f32 {
        match self {
            Self::Table(starts) => starts[slot],
            Self::Unshared => 0.0,
        }
    }
}

/// One block of a frame's content, packed: where each member sits relative
/// to the block's start, and the extent the block covers.
struct Packed {
    offsets: Vec<(ElementId, Vec2)>,
    extent: Vec2,
}

/// Runs advancing along the flow, [`GAP`] between runs of one band and
/// [`BAND_GAP`] between bands, each run as deep as its deepest member.
/// Across the flow every run starts at the block's start, and each member
/// stands at the later of its slot's start and the end of the member
/// before it plus the shoulder gap. Nothing is centred, so a box that
/// grows moves only what stands after it.
fn pack(runs: &[Run], slots: &Slots, flow: Flow) -> Packed {
    let mut offsets = Vec::new();
    let mut along = 0.0_f32;
    let mut breadth = 0.0_f32;
    let mut previous_band = None;
    for run in runs {
        if let Some(previous) = previous_band {
            along += if previous == run.band { GAP } else { BAND_GAP };
        }
        previous_band = Some(run.band);
        let mut free = 0.0_f32;
        for (slot, member) in run.members.iter().enumerate() {
            let across = slots.start(slot).max(free);
            offsets.push((member.id.clone(), flow.compose(along, across)));
            let end = across + flow.across(member.size);
            breadth = breadth.max(end);
            free = end + flow.shoulder_gap();
        }
        along += run
            .members
            .iter()
            .map(|member| flow.along(member.size))
            .fold(0.0_f32, f32::max);
    }
    Packed {
        offsets,
        extent: flow.compose(along, breadth),
    }
}

/// The most members a run inside a block holds before its band wraps into
/// an adjacent run: enough that a block without dependencies still packs
/// into a block, but never below [`STACK_LIMIT`], so a short list stays
/// one run. A leaf box is about four times as wide as tall, so a downward
/// flow, whose runs lay boxes on their wide side, balances at half the
/// members a rightward one stacks.
fn wrap_limit(count: usize, flow: Flow) -> usize {
    let balanced = match flow {
        Flow::Rightward => (1..=count).find(|root| root * root >= count),
        Flow::Downward => (1..=count).find(|root| root * root * 4 >= count),
    };
    balanced.unwrap_or(1).max(STACK_LIMIT)
}

/// The container box around arranged content: room for the header, the
/// padding, and at least the container's own label.
fn framed(content: Vec2, label: f32) -> Vec2 {
    vec2(
        (content.x + 2.0 * PADDING).max(label),
        content.y + HEADER + 2.0 * PADDING,
    )
}

/// Orders every column by the average position of each member's dependency
/// partners; repeated sweeps let mutually dependent columns settle.
/// A member without partners keeps its place.
fn reduce_crossings(columns: &mut [Vec<ElementId>], edges: &Lifted) {
    let mut partners: BTreeMap<ElementId, Vec<ElementId>> = BTreeMap::new();
    for (from, to) in edges {
        partners.entry(from.clone()).or_default().push(to.clone());
        partners.entry(to.clone()).or_default().push(from.clone());
    }

    let mut position: BTreeMap<ElementId, f32> = BTreeMap::new();
    for column in columns.iter() {
        for (index, id) in column.iter().enumerate() {
            position.insert(id.clone(), ordinal(index));
        }
    }

    for _ in 0..ORDERING_SWEEPS {
        for column in columns.iter_mut() {
            let keys: BTreeMap<ElementId, f32> = column
                .iter()
                .map(|id| {
                    let others = partners
                        .get(id)
                        .into_iter()
                        .flatten()
                        .filter_map(|partner| position.get(partner).copied());
                    (id.clone(), average(others).unwrap_or(position[id]))
                })
                .collect();
            column.sort_by(|a, b| {
                keys[a]
                    .partial_cmp(&keys[b])
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| a.cmp(b))
            });
            for (index, id) in column.iter().enumerate() {
                position.insert(id.clone(), ordinal(index));
            }
        }
    }
}

/// A frame's children in the two blocks the frame shows them in, each
/// split into dependency bands. The files hold everything that is not a
/// directory: the files of a directory, the declarations of a file or of a
/// declaration. The subdirectories hold the directories.
struct Blocks {
    files: Vec<Vec<ElementId>>,
    subdirectories: Vec<Vec<ElementId>>,
}

impl Blocks {
    /// Only a lifted pair inside one block bands that block; a pair between
    /// the blocks decides nothing.
    fn of(view: &ArchitectureGraph, frame: &ElementId, lifted: &Lifted) -> Self {
        let (subdirectories, files): (BTreeSet<ElementId>, BTreeSet<ElementId>) =
            view.contents_of(frame).cloned().partition(|id| {
                view.element(id)
                    .expect("every sibling is an element of the view")
                    .kind()
                    == ElementKind::Directory
            });
        Self {
            files: banded(view, &files, lifted),
            subdirectories: banded(view, &subdirectories, lifted),
        }
    }
}

/// One block's members split into dependency bands over the lifted pairs
/// with both ends in the block. Longest-path layers become the bands, and
/// each band stands in order of its members' names, whatever the case of
/// their letters. The order reads only the members and the dependencies
/// lifted to them, so it is the same in every cut that draws them and
/// differs only in what is open. A box's
/// own name decides, never a plan's rename for it: renaming a box never
/// moves it.
fn banded(
    view: &ArchitectureGraph,
    members: &BTreeSet<ElementId>,
    lifted: &Lifted,
) -> Vec<Vec<ElementId>> {
    let inside: Lifted = lifted
        .iter()
        .filter(|(from, to)| members.contains(from) && members.contains(to))
        .cloned()
        .collect();
    let layer = layers(members, &inside);
    let mut grouped: BTreeMap<usize, Vec<ElementId>> = BTreeMap::new();
    for member in members {
        grouped
            .entry(layer[member])
            .or_default()
            .push(member.clone());
    }
    let name_of = |id: &ElementId| -> String {
        view.element(id)
            .expect("every sibling is an element of the view")
            .name()
            .as_str()
            .to_lowercase()
    };
    let mut bands: Vec<Vec<ElementId>> = grouped.into_values().collect();
    for band in &mut bands {
        band.sort_by_cached_key(|id| (name_of(id), id.clone()));
    }
    bands
}

/// Longest-path layering: an element sits one layer past everything that
/// depends on it. A cycle cuts at the revisit; the walk visits nodes and
/// their dependents in order of id, so a cycle always cuts at the same
/// place.
fn layers(nodes: &BTreeSet<ElementId>, edges: &Lifted) -> BTreeMap<ElementId, usize> {
    fn visit(
        node: &ElementId,
        incoming: &BTreeMap<&ElementId, BTreeSet<&ElementId>>,
        memo: &mut BTreeMap<ElementId, usize>,
        visiting: &mut BTreeSet<ElementId>,
    ) -> usize {
        if let Some(layer) = memo.get(node) {
            return *layer;
        }
        if !visiting.insert(node.clone()) {
            return 0;
        }
        let layer = incoming
            .get(node)
            .into_iter()
            .flatten()
            .map(|from| visit(from, incoming, memo, visiting) + 1)
            .max()
            .unwrap_or(0);
        visiting.remove(node);
        memo.insert(node.clone(), layer);
        layer
    }

    let mut incoming: BTreeMap<&ElementId, BTreeSet<&ElementId>> = BTreeMap::new();
    for (from, to) in edges {
        incoming.entry(to).or_default().insert(from);
    }
    let mut memo = BTreeMap::new();
    let mut visiting = BTreeSet::new();
    for node in nodes {
        visit(node, &incoming, &mut memo, &mut visiting);
    }
    memo
}

fn average(values: impl Iterator<Item = f32>) -> Option<f32> {
    let mut sum = 0.0_f32;
    let mut count = 0.0_f32;
    for value in values {
        sum += value;
        count += 1.0;
    }
    (count > 0.0).then(|| sum / count)
}

fn ordinal(index: usize) -> f32 {
    f32::from(u16::try_from(index).unwrap_or(u16::MAX))
}

fn growth_of(weight: usize) -> f32 {
    f32::from(u16::try_from(weight).unwrap_or(u16::MAX)).sqrt() * WEIGHT_GROWTH
}

/// The width a box offers what it writes along its top: its name, glyph
/// included, after the name its file count, and after that the row of its
/// mark labels, so the canvas never has to write one over another.
fn label_extent(label: &Label) -> f32 {
    label_width(&label.text()) + count_width(label.aside.count()) + marks_width(&label.marks)
}

/// The width a file count claims after a name: the clearance that keeps it
/// off the name, and its words at [`FILE_COUNT_SIZE`]. A label without a count
/// claims nothing.
fn count_width(count: Option<FileCount>) -> f32 {
    count.map_or(0.0, |count| {
        FILE_COUNT_CLEARANCE + characters(&count.words()) * ADVANCE * FILE_COUNT_SIZE / LABEL_SIZE
    })
}

fn label_width(name: &str) -> f32 {
    (characters(name) * ADVANCE + 26.0).max(60.0)
}

/// The width the row of mark labels claims beside a name: the clearance
/// that keeps it off the name, and the labels with the spacing between
/// them. A box without marks claims nothing.
fn marks_width(marks: &[MarkTag]) -> f32 {
    if marks.is_empty() {
        return 0.0;
    }
    let advance = ADVANCE * MARK_SIZE / LABEL_SIZE;
    let text: f32 = marks
        .iter()
        .map(|mark| characters(&mark.text) * advance)
        .sum();
    let between = counted(marks.len() - 1) * MARK_SPACING;
    MARK_CLEARANCE + text + between
}

fn characters(text: &str) -> f32 {
    counted(text.chars().count())
}

fn counted(count: usize) -> f32 {
    f32::from(u16::try_from(count).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{add, contain, id};
    use crate::glyph;
    use crate::label::Aside;
    use cutaway_architecture::{
        AnalyzerName, Colour, Element, ElementName, Mark, MarkLabel, PackageName, Relation,
    };
    use cutaway_lenses::{Cut, boundary_view};

    /// An element of the kind its id names, standing on its own.
    fn add_top(graph: &mut ArchitectureGraph, text: &str) -> ElementId {
        add(graph, text);
        id(text)
    }

    /// An element of the kind its id names, inside `parent`.
    fn add_inside(graph: &mut ArchitectureGraph, parent: &ElementId, text: &str) -> ElementId {
        add(graph, text);
        contain(graph, parent.as_str(), text);
        id(text)
    }

    fn depend(graph: &mut ArchitectureGraph, from: &ElementId, to: &ElementId) {
        graph
            .add_relation(Relation {
                from: from.clone(),
                to: to.clone(),
                kind: RelationKind::DependsOn,
            })
            .unwrap();
    }

    fn no_weights() -> BTreeMap<ElementId, usize> {
        BTreeMap::new()
    }

    #[test]
    fn a_dependency_reads_from_left_to_right() {
        let mut graph = ArchitectureGraph::new();
        let dependent = add_top(&mut graph, "app");
        let dependency = add_top(&mut graph, "domain");
        depend(&mut graph, &dependent, &dependency);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&dependent].max.x < layout.rects[&dependency].min.x);
    }

    #[test]
    fn boxes_of_unrelated_boundaries_do_not_overlap() {
        let mut graph = ArchitectureGraph::new();
        let left = add_top(&mut graph, "left");
        let right = add_top(&mut graph, "right");
        let left_a = add_inside(&mut graph, &left, "left/a.rs");
        let left_b = add_inside(&mut graph, &left, "left/b.rs");
        let right_a = add_inside(&mut graph, &right, "right/a.rs");
        depend(&mut graph, &left_a, &right_a);
        depend(&mut graph, &left_b, &right_a);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let separate = [
            (&left, &right),
            (&left_a, &left_b),
            (&left_a, &right_a),
            (&left_b, &right_a),
        ];
        for (a, b) in separate {
            assert!(
                !layout.rects[a]
                    .shrink(1.0)
                    .intersects(layout.rects[b].shrink(1.0)),
                "{a} and {b} overlap"
            );
        }
    }

    #[test]
    fn a_boundary_with_more_concepts_gets_a_bigger_box() {
        let mut graph = ArchitectureGraph::new();
        let heavy = add_top(&mut graph, "alpha");
        let light = add_top(&mut graph, "omega");

        let weights = BTreeMap::from([(heavy.clone(), 49), (light.clone(), 0)]);
        let layout = compute(
            &graph,
            &weights,
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&heavy].area() > layout.rects[&light].area());
    }

    #[test]
    fn a_crowded_container_packs_into_a_readable_block() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "crowded");
        for index in 0..16 {
            add_inside(&mut graph, &directory, &format!("crowded/m{index:02}.rs"));
            add_inside(&mut graph, &directory, &format!("crowded/d{index:02}"));
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let box_of = layout.rects[&directory];
        let aspect = box_of.width() / box_of.height();
        assert!(
            (0.34..=3.0).contains(&aspect),
            "a container of 16 files and 16 subdirectories reads at {aspect}:1"
        );
    }

    #[test]
    fn packed_children_never_overlap() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "mixed");
        let mut children = Vec::new();
        for index in 0..12 {
            let file = add_inside(&mut graph, &directory, &format!("mixed/m{index:02}.rs"));
            let subdirectory = add_inside(&mut graph, &directory, &format!("mixed/d{index:02}"));
            // Every third file and subdirectory holds two of its own, so runs
            // meet boxes of very different sizes in both blocks.
            if index % 3 == 0 {
                for inner in 0..2 {
                    add_inside(
                        &mut graph,
                        &file,
                        &format!("mixed/m{index:02}.rs#function:inner_{inner}"),
                    );
                    add_inside(
                        &mut graph,
                        &subdirectory,
                        &format!("mixed/d{index:02}/i{inner}.rs"),
                    );
                }
            }
            children.extend([file, subdirectory]);
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        for (index, a) in children.iter().enumerate() {
            assert!(
                layout.rects[&directory].contains_rect(layout.rects[a]),
                "{a} escapes its container"
            );
            for b in &children[index + 1..] {
                assert!(
                    !layout.rects[a]
                        .shrink(1.0)
                        .intersects(layout.rects[b].shrink(1.0)),
                    "{a} and {b} overlap"
                );
            }
        }
    }

    #[test]
    fn a_siblings_dependency_sits_in_a_band_beneath_it() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        // The dependent sorts after its dependency by name, so only the
        // layering can put it first along the flow.
        let dependent = add_inside(&mut graph, &directory, "pkg/z-app.rs");
        let dependency = add_inside(&mut graph, &directory, "pkg/a-domain.rs");
        depend(&mut graph, &dependent, &dependency);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&dependent].max.y < layout.rects[&dependency].min.y);
    }

    #[test]
    fn a_dependency_between_nested_descendants_orders_their_enclosing_frames() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        // The frames hold no direct edge of their own; only the edge
        // between their grandchildren says which one reads first.
        let dependent_frame = add_inside(&mut graph, &directory, "pkg/z-user");
        let dependency_frame = add_inside(&mut graph, &directory, "pkg/a-used");
        let dependent = add_inside(&mut graph, &dependent_frame, "pkg/z-user/inner.rs");
        let dependency = add_inside(&mut graph, &dependency_frame, "pkg/a-used/inner.rs");
        depend(&mut graph, &dependent, &dependency);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&dependent_frame].max.y < layout.rects[&dependency_frame].min.y);
    }

    #[test]
    fn the_flow_turns_at_each_nesting_level() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        // Every dependent sorts after its dependency by name, so only the
        // layering can put it first along each level's flow.
        let outer_dependent = add_inside(&mut graph, &directory, "pkg/z-user");
        let outer_dependency = add_inside(&mut graph, &directory, "pkg/a-used");
        let inner_dependent = add_inside(&mut graph, &outer_dependent, "pkg/z-user/z-caller");
        let inner_dependency = add_inside(&mut graph, &outer_dependent, "pkg/z-user/a-callee");
        let deep_dependent =
            add_inside(&mut graph, &inner_dependent, "pkg/z-user/z-caller/z-top.rs");
        let deep_dependency = add_inside(
            &mut graph,
            &inner_dependent,
            "pkg/z-user/z-caller/a-bottom.rs",
        );
        depend(&mut graph, &outer_dependent, &outer_dependency);
        depend(&mut graph, &inner_dependent, &inner_dependency);
        depend(&mut graph, &deep_dependent, &deep_dependency);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(
            layout.rects[&outer_dependent].max.y < layout.rects[&outer_dependency].min.y,
            "a top-level frame's contents flow downward"
        );
        assert!(
            layout.rects[&inner_dependent].max.x < layout.rects[&inner_dependency].min.x,
            "one level deeper the flow turns rightward"
        );
        assert!(
            layout.rects[&deep_dependent].max.y < layout.rects[&deep_dependency].min.y,
            "another level deeper it turns downward again"
        );
    }

    #[test]
    fn a_wide_layer_wraps_into_adjacent_runs_instead_of_one_long_line() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "hub");
        let sink = add_inside(&mut graph, &directory, "hub/sink.rs");
        let callers: Vec<ElementId> = (0..10)
            .map(|index| add_inside(&mut graph, &directory, &format!("hub/c{index}.rs")))
            .collect();
        for caller in &callers {
            depend(&mut graph, caller, &sink);
        }
        // Enough subdirectories that a limit counted over the whole frame
        // would let a run of files hold four.
        for index in 0..30 {
            add_inside(&mut graph, &directory, &format!("hub/d{index:02}"));
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        for caller in &callers {
            assert!(
                layout.rects[caller].max.y < layout.rects[&sink].min.y,
                "{caller} does not read before its dependency"
            );
        }
        let runs = runs_in(&layout, &directory, &callers);
        assert!(runs.len() > 1, "ten callers line up into one run");
        assert!(
            runs.iter().all(|run| run.len() <= 3),
            "a run of files outgrows the wrap limit of the files alone"
        );
    }

    #[test]
    fn independent_children_spread_into_several_runs() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "flat");
        let files: Vec<ElementId> = (0..12)
            .map(|index| add_inside(&mut graph, &directory, &format!("flat/m{index:02}.rs")))
            .collect();
        let subdirectories: Vec<ElementId> = (0..12)
            .map(|index| add_inside(&mut graph, &directory, &format!("flat/d{index:02}")))
            .collect();

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(
            runs_in(&layout, &directory, &files).len() > 1,
            "twelve independent files form one long line"
        );
        assert!(
            runs_in(&layout, &directory, &subdirectories).len() > 1,
            "twelve independent subdirectories form one long line"
        );
        let box_of = layout.rects[&directory];
        let aspect = box_of.width() / box_of.height();
        assert!(
            (0.34..=3.0).contains(&aspect),
            "twelve independent files and twelve subdirectories read at {aspect}:1"
        );
    }

    #[test]
    fn three_or_fewer_children_line_up_in_one_run() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "small");
        let files: Vec<ElementId> = (0..3)
            .map(|index| add_inside(&mut graph, &directory, &format!("small/m{index}.rs")))
            .collect();
        let subdirectories: Vec<ElementId> = (0..3)
            .map(|index| add_inside(&mut graph, &directory, &format!("small/d{index}")))
            .collect();

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert_eq!(
            runs_in(&layout, &directory, &files).len(),
            1,
            "three files wrap into several runs"
        );
        assert_eq!(
            runs_in(&layout, &directory, &subdirectories).len(),
            1,
            "three subdirectories wrap into several runs"
        );
    }

    #[test]
    fn the_same_view_yields_the_same_layout_every_time() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "det");
        let sink = add_inside(&mut graph, &directory, "det/sink.rs");
        for index in 0..7 {
            let module = add_inside(&mut graph, &directory, &format!("det/m{index}.rs"));
            depend(&mut graph, &module, &sink);
        }

        let first = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let second = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert_eq!(first.rects, second.rects);
    }

    #[test]
    fn packing_keeps_the_dependency_reading_order() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "chain");
        // Each chain runs against the order of the names, so only the
        // dependencies can set it.
        let files: Vec<ElementId> = (0..9)
            .rev()
            .map(|index| add_inside(&mut graph, &directory, &format!("chain/m{index}.rs")))
            .collect();
        let subdirectories: Vec<ElementId> = (0..9)
            .rev()
            .map(|index| add_inside(&mut graph, &directory, &format!("chain/d{index}")))
            .collect();
        for chain in [&files, &subdirectories] {
            for pair in chain.windows(2) {
                depend(&mut graph, &pair[0], &pair[1]);
            }
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        for chain in [&files, &subdirectories] {
            for pair in chain.windows(2) {
                assert!(
                    reads_before(&layout, &directory, &pair[0], &pair[1]),
                    "{} does not read before {}",
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    #[test]
    fn a_box_measures_the_name_it_shows_and_not_the_qualifier_it_carries() {
        let mut graph = ArchitectureGraph::new();
        let nested_frame = add_top(&mut graph, "alpha.rs#type:Alpha");
        let nested = add_inside(&mut graph, &nested_frame, "alpha.rs#function:Alpha::x");
        let plain_frame = add_top(&mut graph, "beta.rs#type:Beta");
        let plain = add_inside(&mut graph, &plain_frame, "beta.rs#function:y");

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let difference = (layout.rects[&nested].width() - layout.rects[&plain].width()).abs();
        assert!(
            difference < 1.0,
            "a name inside the frame it repeats measures as the segment it shows"
        );
    }

    #[test]
    fn a_box_leaves_room_for_the_kind_glyph_beside_the_name() {
        let mut graph = ArchitectureGraph::new();
        let file = add_top(&mut graph, "app.rs");

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&file].width() >= label_width(&format!("{} app.rs", glyph::FILE)));
    }

    /// A directory `app` holding a file with a declaration in it, a
    /// subdirectory two levels deep with a file on each level, and an
    /// empty subdirectory.
    fn nested_files() -> ArchitectureGraph {
        crate::fixture::graph_of(
            &[
                "app",
                "app/main.rs",
                "app/main.rs#type:Main",
                "app/core",
                "app/core/lib.rs",
                "app/core/deep",
                "app/core/deep/leaf.rs",
                "app/empty",
            ],
            &[
                ("app", "app/main.rs"),
                ("app/main.rs", "app/main.rs#type:Main"),
                ("app", "app/core"),
                ("app/core", "app/core/lib.rs"),
                ("app/core", "app/core/deep"),
                ("app/core/deep", "app/core/deep/leaf.rs"),
                ("app", "app/empty"),
            ],
            &[],
        )
    }

    #[test]
    fn a_directory_counts_every_file_beneath_it_at_any_depth() {
        let counts = FileCounts::of(&nested_files());
        assert_eq!(counts.beneath(&id("app")), Some(3));
        assert_eq!(counts.beneath(&id("app/core")), Some(2));
        assert_eq!(counts.beneath(&id("app/core/deep")), Some(1));
        assert_eq!(
            counts.beneath(&id("app/empty")),
            Some(0),
            "a directory holding no files counts zero"
        );
        assert_eq!(
            counts.beneath(&id("app/main.rs")),
            Some(0),
            "a declaration inside a file is no file"
        );
    }

    #[test]
    fn a_closed_directory_has_room_for_its_name_and_its_count() {
        let graph = nested_files();
        let view = boundary_view(&graph, &Cut::whole()).unwrap();
        let counts = FileCounts::of(&graph);
        let app = id("app");

        let layout = compute(&view.graph, &no_weights(), &counts, &Renames::default());

        let label = Labels::of(&view.graph).counting(&counts).label(&app);
        assert_eq!(
            label.aside,
            Aside::Count(FileCount(3)),
            "a closed directory carries its count and no glyph"
        );
        let room = count_width(label.aside.count());
        assert!(room > 0.0);
        assert!(
            layout.rects[&app].width() >= label_width(&label.text()) + room,
            "the box fits the name, the clearance and the count's words"
        );
    }

    #[test]
    fn a_folded_box_writes_the_count_of_the_files_beneath_it() {
        let graph = crate::fixture::graph_of(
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
        let counts = FileCounts::of(&graph);

        let label = Labels::of(&view.graph)
            .counting(&counts)
            .label(&id("crates/app"));
        assert_eq!(label.name, "crates/app/", "the chain folds into one box");
        assert_eq!(label.aside, Aside::Count(FileCount(1)));
    }

    /// A lone directory `engine` carrying a mark of each of these labels.
    fn marked(labels: &[&str]) -> ArchitectureGraph {
        let marks = labels
            .iter()
            .map(|label| Mark {
                analyzer: AnalyzerName::new("Alpha").unwrap(),
                label: MarkLabel::new(*label).unwrap(),
                package: PackageName::new("acme-engine").unwrap(),
                colour: Colour {
                    red: 10,
                    green: 20,
                    blue: 30,
                },
            })
            .collect();
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                id("engine"),
                ElementName::new("engine").unwrap(),
                marks,
            ))
            .unwrap();
        graph
    }

    fn width_of_engine(graph: &ArchitectureGraph) -> f32 {
        compute(
            graph,
            &no_weights(),
            &FileCounts::of(graph),
            &Renames::default(),
        )
        .rects[&id("engine")]
            .width()
    }

    #[test]
    fn a_box_without_marks_reserves_nothing_beside_its_name() {
        let graph = marked(&[]);
        let counts = FileCounts::of(&graph);
        let label = Labels::of(&graph).counting(&counts).label(&id("engine"));
        let written = label_width(&label.text()) + count_width(label.aside.count());
        assert!((width_of_engine(&graph) - written).abs() < 0.01);
    }

    #[test]
    fn a_marked_box_reserves_room_for_its_row_of_labels_beside_its_name() {
        let one = width_of_engine(&marked(&["alpha package"]));
        let two = width_of_engine(&marked(&["alpha package", "alpha workspace"]));
        let bare = width_of_engine(&marked(&[]));
        let row = |labels: &[&str]| -> f32 {
            let advance = ADVANCE * MARK_SIZE / LABEL_SIZE;
            let text: f32 = labels.iter().map(|label| characters(label) * advance).sum();
            text + MARK_SPACING * counted(labels.len() - 1)
        };
        assert!(
            one >= bare + MARK_CLEARANCE + row(&["alpha package"]),
            "the box widens by the clearance and the label"
        );
        assert!(
            two >= bare + MARK_CLEARANCE + row(&["alpha package", "alpha workspace"]),
            "a second label widens the row by itself and the spacing before it"
        );
    }

    #[test]
    fn the_name_and_the_row_of_mark_labels_never_overlap() {
        let graph = marked(&["alpha package", "alpha workspace"]);
        let label = Labels::of(&graph).label(&id("engine"));
        let width = width_of_engine(&graph);
        let inset = crate::canvas::NAME_INSET.x;
        let name_ends = inset + characters(&label.text()) * ADVANCE;
        let row = marks_width(&label.marks) - MARK_CLEARANCE;
        let row_starts = width - inset - row;
        assert!(
            row_starts - name_ends >= MARK_CLEARANCE,
            "the name ends at {name_ends} and the labels start at {row_starts}"
        );
    }

    /// Whether `a` reads before `b` inside the frame `parent` holding both:
    /// earlier along the frame's flow, and at one place along it, earlier
    /// across it.
    fn reads_before(layout: &Layout, parent: &ElementId, a: &ElementId, b: &ElementId) -> bool {
        let flow = flow_inside(layout, parent);
        let (a, b) = (layout.rects[a].min.to_vec2(), layout.rects[b].min.to_vec2());
        let along = flow.along(a) - flow.along(b);
        if along.abs() >= 0.5 {
            return along < 0.0;
        }
        flow.across(a) < flow.across(b)
    }

    /// The flow inside a frame drawn in the layout.
    fn flow_inside(layout: &Layout, frame: &ElementId) -> Flow {
        let depth = layout
            .containers
            .iter()
            .find(|nested| &nested.id == frame)
            .map(|nested| nested.depth)
            .expect("the frame is drawn as a frame");
        Flow::at(depth)
    }

    /// Some children of `frame` grouped into the runs they stand in: runs in
    /// order along the frame's flow, each run's members in order across it.
    fn runs_in(layout: &Layout, frame: &ElementId, children: &[ElementId]) -> Vec<Vec<ElementId>> {
        let flow = flow_inside(layout, frame);
        let corner = |id: &ElementId| layout.rects[id].min.to_vec2();
        let mut ordered: Vec<&ElementId> = children.iter().collect();
        ordered.sort_by(|a, b| {
            let (a, b) = (corner(a), corner(b));
            flow.along(a)
                .total_cmp(&flow.along(b))
                .then(flow.across(a).total_cmp(&flow.across(b)))
        });
        let mut runs: Vec<Vec<ElementId>> = Vec::new();
        let mut run_along = None;
        for id in ordered {
            let along = flow.along(corner(id));
            match (runs.last_mut(), run_along) {
                (Some(run), Some(start)) if along - start < 0.5 => run.push(id.clone()),
                _ => {
                    runs.push(vec![id.clone()]);
                    run_along = Some(along);
                }
            }
        }
        runs
    }

    /// Where the content of `frame` starts across the frame's flow.
    fn content_start_across(layout: &Layout, frame: &ElementId) -> f32 {
        let content = layout.rects[frame].min + vec2(PADDING, HEADER + PADDING);
        flow_inside(layout, frame).across(content.to_vec2())
    }

    /// The children of every frame of a view, keyed by the frame.
    fn frames_of(view: &ArchitectureGraph) -> BTreeMap<ElementId, Vec<ElementId>> {
        view.elements()
            .map(|element| {
                let children: Vec<ElementId> = view.contents_of(&element.id).cloned().collect();
                (element.id.clone(), children)
            })
            .filter(|(_, children)| !children.is_empty())
            .collect()
    }

    /// Asserts that every two siblings drawn in both cuts read in the same
    /// order in both.
    fn assert_sibling_order_holds(graph: &ArchitectureGraph, before: &Cut, after: &Cut) {
        let weights = concept_weights(graph);
        let draw = |cut: &Cut| {
            let view = boundary_view(graph, cut).unwrap();
            let layout = compute(
                &view.graph,
                &weights,
                &FileCounts::of(&view.graph),
                &Renames::default(),
            );
            (frames_of(&view.graph), layout)
        };
        let (frames, first) = draw(before);
        let (later_frames, second) = draw(after);
        for (parent, children) in &frames {
            let Some(later_children) = later_frames.get(parent) else {
                continue;
            };
            let shared: Vec<&ElementId> = children
                .iter()
                .filter(|child| later_children.contains(child))
                .collect();
            for (index, a) in shared.iter().enumerate() {
                for b in &shared[index + 1..] {
                    assert_eq!(
                        reads_before(&first, parent, a, b),
                        reads_before(&second, parent, a, b),
                        "{a} and {b} inside {parent} swap places between {:?} and {:?}",
                        before.open,
                        after.open,
                    );
                }
            }
        }
    }

    /// A project several levels deep, under the root `.`; every path sits
    /// inside the path before its last `/`.
    ///
    /// - `engine/core` and `engine/core-io` depend on each other only
    ///   through their descendants, and both on `engine/base`. Opening
    ///   `core` turns its edges from `core`'s into its children's, which
    ///   sort after `core-io`'s: the cycle's edges change in order and in
    ///   number.
    /// - `kit/alpha`'s files depend on `kit/zeta.rs` twice and on
    ///   `kit/xeno.rs` once, so opening it multiplies the edges it carries.
    /// - `app` and `engine` depend on each other, and `util`'s files are
    ///   depended on from far away.
    fn layered_project() -> ArchitectureGraph {
        let paths = [
            "README.md",
            "app",
            "app/main.rs",
            "app/ui",
            "app/ui/view.rs",
            "app/ui/input.rs",
            "app/cli",
            "app/cli/args.rs",
            "app/cli/run.rs",
            "engine",
            "engine/base",
            "engine/base/model.rs",
            "engine/base/store.rs",
            "engine/core",
            "engine/core/lib.rs",
            "engine/core/wire.rs",
            "engine/core/run",
            "engine/core/run/a.rs",
            "engine/core/run/b.rs",
            "engine/core-io",
            "engine/core-io/read.rs",
            "engine/core-io/write.rs",
            "kit",
            "kit/alpha",
            "kit/alpha/one.rs",
            "kit/alpha/two.rs",
            "kit/alpha/three.rs",
            "kit/beta.rs",
            "kit/xeno.rs",
            "kit/yarn.rs",
            "kit/zeta.rs",
            "util",
            "util/fmt.rs",
            "util/log.rs",
            "util/time.rs",
        ];
        let contains: Vec<(&str, &str)> = paths
            .iter()
            .map(|path| {
                (
                    path.rsplit_once('/').map_or(".", |(parent, _)| parent),
                    *path,
                )
            })
            .collect();
        let elements: Vec<&str> = std::iter::once(".").chain(paths).collect();
        crate::fixture::graph_of(
            &elements,
            &contains,
            &[
                ("engine/core/run/a.rs", "engine/core-io/read.rs"),
                ("engine/core-io/write.rs", "engine/core/wire.rs"),
                ("engine/core/lib.rs", "engine/base/model.rs"),
                ("engine/core-io/read.rs", "engine/base/store.rs"),
                ("engine/core/run/b.rs", "engine/core/lib.rs"),
                ("kit/alpha/one.rs", "kit/zeta.rs"),
                ("kit/alpha/two.rs", "kit/zeta.rs"),
                ("kit/alpha/three.rs", "kit/xeno.rs"),
                ("kit/beta.rs", "kit/yarn.rs"),
                ("kit/alpha/one.rs", "engine/core/lib.rs"),
                ("app/cli/run.rs", "app/ui/view.rs"),
                ("app/ui/view.rs", "engine/core/wire.rs"),
                ("app/cli/run.rs", "engine/core-io/write.rs"),
                ("engine/base/store.rs", "app/ui/input.rs"),
                ("app/main.rs", "util/log.rs"),
                ("app/ui/view.rs", "util/time.rs"),
                ("kit/beta.rs", "util/fmt.rs"),
                ("README.md", "util/fmt.rs"),
            ],
        )
    }

    #[test]
    fn opening_a_box_never_changes_the_order_of_its_siblings() {
        let graph = layered_project();
        let start = Cut::whole();
        let start_view = boundary_view(&graph, &start).unwrap();
        for boundary in &start_view.openable {
            let mut opened = start.clone();
            assert!(opened.expand(&start_view, boundary));
            assert_sibling_order_holds(&graph, &start, &opened);
        }

        // Open one box at a time, down to the deepest frame.
        let mut cut = start;
        loop {
            let view = boundary_view(&graph, &cut).unwrap();
            let Some(next) = view.openable.iter().next() else {
                break;
            };
            let mut opened = cut.clone();
            assert!(opened.expand(&view, next));
            assert_sibling_order_holds(&graph, &cut, &opened);
            cut = opened;
        }
    }

    #[test]
    fn boxes_without_dependencies_stand_in_order_of_name_ignoring_case() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "project");
        let cargo = add_inside(&mut graph, &directory, "project/Cargo.toml");
        let claude = add_inside(&mut graph, &directory, "project/CLAUDE.md");
        let flake = add_inside(&mut graph, &directory, "project/flake.nix");
        let license = id("project/LICENSE");
        graph
            .add_element(Element::file(
                license.clone(),
                ElementName::new("LICENSE").unwrap(),
                None,
            ))
            .unwrap();
        crate::fixture::contain(&mut graph, "project", "project/LICENSE");

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let expected = [&cargo, &claude, &flake, &license];
        for pair in expected.windows(2) {
            assert!(
                reads_before(&layout, &directory, pair[0], pair[1]),
                "{} does not read before {}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn columns_reorder_so_that_edges_do_not_cross() {
        let mut graph = ArchitectureGraph::new();
        let upper = add_top(&mut graph, "a-upper");
        let lower = add_top(&mut graph, "b-lower");
        let crossed = add_top(&mut graph, "x-crossed");
        let straight = add_top(&mut graph, "y-straight");
        // With alphabetic order in both columns these two edges cross.
        depend(&mut graph, &upper, &straight);
        depend(&mut graph, &lower, &crossed);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let above =
            |a: &ElementId, b: &ElementId| layout.rects[a].center().y < layout.rects[b].center().y;
        assert_eq!(above(&upper, &lower), above(&straight, &crossed));
    }

    #[test]
    fn the_files_of_a_frame_stand_before_its_subdirectories() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        // Every file sorts after every subdirectory by name, so only the
        // split into files and subdirectories can put the files first.
        let files = [
            add_inside(&mut graph, &directory, "pkg/z1.rs"),
            add_inside(&mut graph, &directory, "pkg/z2.rs"),
        ];
        let inner = add_inside(&mut graph, &directory, "pkg/a");
        let subdirectories = [inner.clone(), add_inside(&mut graph, &directory, "pkg/b")];
        let inner_file = add_inside(&mut graph, &inner, "pkg/a/z.rs");
        let inner_subdirectory = add_inside(&mut graph, &inner, "pkg/a/a");

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        for file in &files {
            for subdirectory in &subdirectories {
                assert!(
                    layout.rects[file].max.y < layout.rects[subdirectory].min.y,
                    "{file} does not stand above {subdirectory} in a downward frame"
                );
            }
        }
        assert!(
            layout.rects[&inner_file].max.x < layout.rects[&inner_subdirectory].min.x,
            "{inner_file} does not stand left of {inner_subdirectory} in a rightward frame"
        );
    }

    #[test]
    fn the_files_of_a_frame_stand_in_a_table() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        let names = [
            "a.rs",
            "bbbbbbbbbbbbbbbb.rs",
            "cc.rs",
            "dddddddddd.rs",
            "e.rs",
            "ffff.rs",
            "ggggggggggggggggggggg.rs",
            "x.rs",
            "yyyyyyyyyyy.rs",
        ];
        let files: Vec<ElementId> = names
            .iter()
            .map(|name| add_inside(&mut graph, &directory, &format!("pkg/{name}")))
            .collect();
        // A second band, so the table spans the runs of both.
        depend(&mut graph, &files[0], &files[7]);
        depend(&mut graph, &files[0], &files[8]);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        let runs = runs_in(&layout, &directory, &files);
        assert!(runs.len() > 2, "nine files form only {} runs", runs.len());
        let slots = runs.iter().map(Vec::len).max().unwrap();
        for slot in 0..slots {
            let starts: BTreeSet<u32> = runs
                .iter()
                .filter_map(|run| run.get(slot))
                .map(|file| layout.rects[file].min.x.to_bits())
                .collect();
            assert_eq!(starts.len(), 1, "slot {slot} starts at {starts:?}");
        }
    }

    /// A directory of nine files in three runs of three, the fifth file
    /// holding two declarations that are drawn only when `open`.
    fn table_with_one_file(open: bool) -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        for index in 1..=9 {
            add_inside(&mut graph, &directory, &format!("pkg/f{index}.rs"));
        }
        if open {
            let file = id("pkg/f5.rs");
            add_inside(
                &mut graph,
                &file,
                "pkg/f5.rs#function:a_function_with_a_long_name",
            );
            add_inside(&mut graph, &file, "pkg/f5.rs#type:AnotherLongTypeName");
        }
        graph
    }

    #[test]
    fn table_columns_follow_closed_sizes_so_an_open_file_moves_only_what_follows_it() {
        let open_graph = table_with_one_file(true);
        let weights = concept_weights(&open_graph);
        let closed_graph = table_with_one_file(false);
        let closed = compute(
            &closed_graph,
            &weights,
            &FileCounts::of(&closed_graph),
            &Renames::default(),
        );
        let open = compute(
            &open_graph,
            &weights,
            &FileCounts::of(&open_graph),
            &Renames::default(),
        );
        let file = |index: usize| id(&format!("pkg/f{index}.rs"));
        let opened = file(5);
        assert!(
            open.rects[&opened].width() > closed.rects[&opened].width(),
            "the open file is no wider than the closed one"
        );

        for before in [1, 2, 3, 4].map(file) {
            assert_eq!(
                closed.rects[&before].min, open.rects[&before].min,
                "{before} stands before the open file and moves"
            );
        }
        assert!(
            open.rects[&file(6)].min.x > closed.rects[&file(6)].min.x,
            "the file after the open one in its run is not pushed aside"
        );
        for later in [7, 8, 9].map(file) {
            assert_eq!(
                closed.rects[&later].min.x.to_bits(),
                open.rects[&later].min.x.to_bits(),
                "{later} in a later run moves sideways"
            );
            assert!(
                open.rects[&later].min.y > closed.rects[&later].min.y,
                "{later} in a later run is not pushed down"
            );
        }
    }

    #[test]
    fn a_dependency_between_two_subdirectories_still_orders_them() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        add_inside(&mut graph, &directory, "pkg/lib.rs");
        // The dependent sorts after its dependency by name, so only the
        // layering can put it first along the flow.
        let dependent = add_inside(&mut graph, &directory, "pkg/z-user");
        let dependency = add_inside(&mut graph, &directory, "pkg/a-used");
        depend(&mut graph, &dependent, &dependency);

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert!(layout.rects[&dependent].max.y < layout.rects[&dependency].min.y);
    }

    #[test]
    fn a_dependency_between_a_file_and_a_subdirectory_does_not_move_either_block() {
        let build = |wired: bool| {
            let mut graph = ArchitectureGraph::new();
            let directory = add_top(&mut graph, "pkg");
            let first = add_inside(&mut graph, &directory, "pkg/a.rs");
            let second = add_inside(&mut graph, &directory, "pkg/b.rs");
            let left = add_inside(&mut graph, &directory, "pkg/x");
            let right = add_inside(&mut graph, &directory, "pkg/y");
            let inner = add_inside(&mut graph, &left, "pkg/x/inner.rs");
            if wired {
                depend(&mut graph, &right, &first);
                depend(&mut graph, &inner, &second);
                depend(&mut graph, &second, &right);
            }
            compute(
                &graph,
                &no_weights(),
                &FileCounts::of(&graph),
                &Renames::default(),
            )
        };
        assert_eq!(build(false).rects, build(true).rects);
    }

    /// Asserts that opening one box between two cuts leaves in place every
    /// box standing before it: before it in its own frame, or before one of
    /// its enclosing frames in that frame's parent, and everything inside
    /// those. Returns how many boxes it checked.
    fn assert_everything_before_stays(
        graph: &ArchitectureGraph,
        before: &Cut,
        after: &Cut,
        opened: &ElementId,
    ) -> usize {
        let weights = concept_weights(graph);
        let view = boundary_view(graph, before).unwrap();
        let first = compute(
            &view.graph,
            &weights,
            &FileCounts::of(&view.graph),
            &Renames::default(),
        );
        let later_view = boundary_view(graph, after).unwrap();
        let second = compute(
            &later_view.graph,
            &weights,
            &FileCounts::of(&later_view.graph),
            &Renames::default(),
        );
        let frames = frames_of(&view.graph);
        let parent_of: BTreeMap<&ElementId, &ElementId> = frames
            .iter()
            .flat_map(|(frame, children)| children.iter().map(move |child| (child, frame)))
            .collect();

        let mut pending: Vec<&ElementId> = Vec::new();
        let mut current = opened;
        while let Some(frame) = parent_of.get(current) {
            pending.extend(
                frames[*frame]
                    .iter()
                    .filter(|sibling| reads_before(&first, frame, sibling, current)),
            );
            current = frame;
        }
        let mut checked = 0;
        while let Some(id) = pending.pop() {
            pending.extend(frames.get(id).into_iter().flatten());
            let stayed = second
                .rects
                .get(id)
                .unwrap_or_else(|| panic!("{id} is drawn only before {opened} opens"));
            assert_eq!(
                first.rects[id].min, stayed.min,
                "{id} stands before {opened} and moves when it opens"
            );
            checked += 1;
        }
        checked
    }

    #[test]
    fn opening_a_box_leaves_everything_before_it_in_place() {
        let graph = layered_project();
        let start = Cut::whole();
        let start_view = boundary_view(&graph, &start).unwrap();
        let mut checked = 0;
        for boundary in &start_view.openable {
            let mut opened = start.clone();
            assert!(opened.expand(&start_view, boundary));
            checked += assert_everything_before_stays(&graph, &start, &opened, boundary);
        }

        // Open one box at a time, down to the deepest frame.
        let mut cut = start;
        loop {
            let view = boundary_view(&graph, &cut).unwrap();
            let Some(next) = view.openable.iter().next() else {
                break;
            };
            let mut opened = cut.clone();
            assert!(opened.expand(&view, next));
            checked += assert_everything_before_stays(&graph, &cut, &opened, next);
            cut = opened;
        }
        assert!(checked > 0, "no box stands before any opened box");
    }

    #[test]
    fn nothing_in_a_frame_is_centred() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        let mut frames = vec![directory.clone()];
        let mut children = BTreeMap::new();
        let mut inside = |graph: &mut ArchitectureGraph, frame: &ElementId, text: &str| {
            let child = add_inside(graph, frame, text);
            children
                .entry(frame.clone())
                .or_insert_with(Vec::new)
                .push(child.clone());
            child
        };
        // Four files of different widths wrap into a full run and a short
        // one; the subdirectories differ in size, and one of them holds a
        // frame of its own whose runs differ too.
        for name in ["a.rs", "a-much-longer-name.rs", "b.rs", "c.rs"] {
            inside(&mut graph, &directory, &format!("pkg/{name}"));
        }
        for name in ["d1", "d2", "d3"] {
            inside(&mut graph, &directory, &format!("pkg/{name}"));
        }
        let nested = inside(&mut graph, &directory, "pkg/nested");
        frames.push(nested.clone());
        for name in ["x.rs", "a-long-file-name.rs", "y.rs", "z.rs", "sub"] {
            inside(&mut graph, &nested, &format!("pkg/nested/{name}"));
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert_eq!(layout.rects[&directory].min, Pos2::ZERO);
        for frame in &frames {
            let flow = flow_inside(&layout, frame);
            let start = content_start_across(&layout, frame);
            for run in runs_in(&layout, frame, &children[frame]) {
                let first = flow.across(layout.rects[&run[0]].min.to_vec2());
                assert!(
                    (first - start).abs() < 0.01,
                    "the run of {} inside {frame} starts at {first}, not at {start}",
                    run[0]
                );
            }
        }
    }

    #[test]
    fn a_lone_top_level_box_stands_at_the_origin() {
        let mut graph = ArchitectureGraph::new();
        let directory = add_top(&mut graph, "pkg");
        for index in 0..5 {
            add_inside(&mut graph, &directory, &format!("pkg/m{index}.rs"));
        }

        let layout = compute(
            &graph,
            &no_weights(),
            &FileCounts::of(&graph),
            &Renames::default(),
        );
        assert_eq!(layout.rects[&directory].min, Pos2::ZERO);
    }
}
