//! Lenses: views of an architecture cut along a frontier of open boundaries.
//!
//! The boundary lens draws the directory tree as nested boxes - every
//! directory and every file, the root included, with the declarations
//! analyzers read inside the files - and a [`Cut`] holds the two independent
//! decisions that shape the picture:
//!
//! - The frontier - `open` - is the set of boundaries whose direct contents
//!   show. A boundary outside it stands as a single closed box, and opening
//!   a boundary reveals exactly one layer: its children arrive closed, and
//!   opening each of them is a step of its own.
//! - The switches - `off` - say which results of which analyzer the picture
//!   leaves out. A [`Switch`] pairs one analyzer with one kind of its
//!   results: its marks, its declared dependencies, its imports, its types,
//!   its functions, its inline modules. The cut holds the switches that are
//!   off, so everything is on in a fresh cut, and a result a later
//!   inspection brings starts on.
//!
//! # What draws
//!
//! - Every directory and every file draws, subject to the frontier and the
//!   scope: the tree is the structure of the picture, and closing a
//!   directory is the way to see less of it. No switch hides one.
//! - A declaration draws while its switch is on. A switched-off declaration
//!   is transparent: it draws no box, what it holds stands in the nearest
//!   drawn box above it, and its dependencies climb there. With types off
//!   and functions on, a type's methods stand directly in its file.
//! - A declaration no analyzer read - one a plan added - stands under no
//!   switch and draws whatever is off.
//! - A dependency takes part in the picture while any of its origins is
//!   switched on - an import under its analyzer's imports, a declared
//!   dependency under its analyzer's declared dependencies - and always when
//!   it has no origin, because a plan drew it. A dependency that takes no
//!   part is as if the graph did not hold it.
//! - A directory shows the marks whose switch is on.
//!
//! Every dependency taking part rolls up to a dependency between the boxes
//! the picture draws. A rolled-up edge remembers the concrete relations it
//! stands for: severing the edge means severing exactly those.
//!
//! A dependency edge attaches each endpoint to the nearest drawn boundary
//! above it, leaf or frame alike. An edge that ends at a frame speaks about
//! the frame's own code or the frame as a whole; the edges into its parts
//! end at the parts.
//!
//! What passes between a boundary and its own contents stays inside it: a
//! relation whose two resolved boundaries stand in containment - the same
//! boundary, or one holding the other - is the outer boundary's internal
//! wiring, not architecture, and it is dropped from the picture. One such
//! relation draws: a dependency whose own target is a directory holding its
//! start, such as a manifest depending on a package at the repository root
//! or a file importing the package it sits in. While that directory draws as
//! a frame around the start's box, the edge runs from the inner box to the
//! frame. A dependency that merely resolves to the frame around its start -
//! its target lies deeper inside the frame, or is a file or a declaration
//! holding the start - stays inside, and so does everything a frame depends
//! on inside itself.
//!
//! # Folding
//!
//! A directory whose whole content is exactly one directory folds into it,
//! and a chain of such directories folds into one box:
//!
//! - The box carries the id of the deepest directory of the chain and the
//!   names of all of them joined by `/`, top down (`crates/app`). Acting on
//!   the box addresses the deepest directory, and only that directory's open
//!   flag opens the box; a flag on a folded-away directory means nothing.
//! - The root never folds into its only child, and a directory never folds
//!   into a file: a directory holding a single file is a box holding that
//!   file.
//! - The box stands for every directory of its chain: a dependency naming
//!   any of them attaches to the box, a scope or a partner naming any of
//!   them is the box, and the box shows the marks of all of them that are
//!   switched on.
//! - Folding reads the graph the lens is given, never what draws: neither a
//!   switch nor the frontier renames a box, and a sibling the graph holds -
//!   one a plan adds, or one only one version of a comparison holds -
//!   unfolds the chain.
//!
//! # The frontier
//!
//! The rules, in order:
//!
//! - A boundary's contents show while the boundary is drawn and open.
//! - An open flag under a closed boundary stays latent: closing a boundary
//!   keeps the flags of everything inside it, so reopening it restores the
//!   reading the reader had built there.
//! - An open flag naming an element the graph does not hold is ignored. The
//!   frontier is a reading preference rather than a claim about the sources,
//!   and re-inspecting a repository routinely removes elements; rejecting a
//!   stale id would leave the reader with no picture at all.
//!
//! The latency rule is what keeps a picture well formed: nothing below a
//! closed boundary reaches the picture, so no box ever floats free of the
//! frame the sources put it in.
//!
//! # A cut scoped to one boundary
//!
//! An open frontier over the whole project puts everything in front of the
//! reader at once. A [`Cut`] therefore carries a scope: the one boundary
//! the picture is about. The rules, in order:
//!
//! - The scoped boundary is the root frame of the picture and always
//!   drawn, whatever the switches say. The frames that contain it are
//!   not: nothing is drawn around the root of a picture, and what holds the
//!   scope is said in words beside it. Only the root's own flag governs its
//!   contents - the frontier above the root speaks about a picture the
//!   reader has left.
//! - What the scope contains shows exactly as the unscoped cut - frontier
//!   and switches alike - would show it.
//! - A partner is an element outside the scope that a dependency taking
//!   part in the picture connects with one inside it, either way round, the
//!   dependencies naming a frame of the scope as a whole included. Each
//!   partner shows as the topmost boundary above it that does not contain
//!   the scope: the largest box disjoint from the scope, which is the entry
//!   holding the partner in the nearest directory or file that holds both.
//!   Several partners behind one such box share it. A partner draws whatever the switches say: the border of a
//!   scoped picture states who the scope talks to, and that answer must not
//!   vanish with a switch.
//! - Only the dependencies that reach into the scope enter the picture.
//!   What passes between two partners is about neither of them and leaves.
//! - A stub stands whole: every opening refuses it and its open flags are
//!   ignored. Looking inside a partner means scoping to that partner.
//!
//! A scope naming an element the graph does not hold is ignored, exactly as
//! a stale open flag is, and for the same reason.

mod search;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::{Index, IndexMut};

pub use search::{AnsweredBy, Hit, find};

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, DeclarationKind, DependencyKind, DependencyOrigin, Element,
    ElementId, ElementKind, ElementName, GraphError, Mark, Relation, RelationKind,
};

/// One kind of result an analyzer adds to the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResultKind {
    /// The marks it states on directories.
    Marks,
    /// The dependencies its manifests declare.
    DeclaredDependencies,
    /// The dependencies its code imports.
    Imports,
    /// The types it reads in files.
    Types,
    /// The functions it reads in files.
    Functions,
    /// The modules it reads written inline in files.
    Modules,
}

impl From<DeclarationKind> for ResultKind {
    fn from(kind: DeclarationKind) -> Self {
        match kind {
            DeclarationKind::Module => Self::Modules,
            DeclarationKind::Type => Self::Types,
            DeclarationKind::Function => Self::Functions,
        }
    }
}

impl From<DependencyKind> for ResultKind {
    fn from(kind: DependencyKind) -> Self {
        match kind {
            DependencyKind::Import => Self::Imports,
            DependencyKind::Declared => Self::DeclaredDependencies,
        }
    }
}

/// One kind of result of one analyzer, which the picture shows or leaves
/// out as one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Switch {
    pub analyzer: AnalyzerName,
    pub kind: ResultKind,
}

impl Switch {
    /// The switch a mark stands under.
    #[must_use]
    pub fn of_mark(mark: &Mark) -> Self {
        Self {
            analyzer: mark.analyzer.clone(),
            kind: ResultKind::Marks,
        }
    }

    /// The switch a dependency origin stands under.
    #[must_use]
    pub fn of_origin(origin: &DependencyOrigin) -> Self {
        Self {
            analyzer: origin.analyzer.clone(),
            kind: origin.kind.into(),
        }
    }

    /// The switch an element stands under: an analyzer's declarations of the
    /// element's kind. None for a directory and a file, which no switch
    /// hides, and for a declaration no analyzer read.
    #[must_use]
    pub fn of_element(element: &Element) -> Option<Self> {
        let kind = match element.kind() {
            ElementKind::Directory | ElementKind::File => return None,
            ElementKind::Module => DeclarationKind::Module,
            ElementKind::Type => DeclarationKind::Type,
            ElementKind::Function => DeclarationKind::Function,
        };
        Some(Self {
            analyzer: element.analyzer()?.clone(),
            kind: kind.into(),
        })
    }
}

/// The switches one graph offers: every pair of an analyzer and a kind of
/// result the graph holds at least one result of. A pair the graph holds
/// nothing of is not offered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switchboard(BTreeSet<Switch>);

impl Switchboard {
    #[must_use]
    pub fn of(graph: &ArchitectureGraph) -> Self {
        let marks = graph
            .elements()
            .flat_map(Element::marks)
            .map(Switch::of_mark);
        let declarations = graph.elements().filter_map(Switch::of_element);
        let dependencies = graph
            .relations()
            .flat_map(|relation| graph.origins(relation))
            .map(Switch::of_origin);
        Self(marks.chain(declarations).chain(dependencies).collect())
    }

    #[must_use]
    pub fn switches(&self) -> &BTreeSet<Switch> {
        &self.0
    }

    /// The analyzers that offer at least one switch.
    #[must_use]
    pub fn analyzers(&self) -> BTreeSet<&AnalyzerName> {
        self.0.iter().map(|switch| &switch.analyzer).collect()
    }

    /// The switches one analyzer offers.
    pub fn switches_of<'b>(
        &'b self,
        analyzer: &'b AnalyzerName,
    ) -> impl Iterator<Item = &'b Switch> + 'b {
        self.0
            .iter()
            .filter(move |switch| switch.analyzer == *analyzer)
    }
}

/// The position a switch is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    On,
    Off,
}

/// Where the picture cuts the tree: the frontier of open boundaries, the
/// switches that are off, and the boundary the picture is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    /// The frontier: boundaries whose direct contents show. Everything else
    /// stands as a single closed box. A flag under a closed boundary stays
    /// latent, and a flag naming no element is ignored.
    pub open: BTreeSet<ElementId>,
    /// The switches that are off. Every switch not held here is on,
    /// including the switches of results no inspection has brought yet.
    pub off: BTreeSet<Switch>,
    /// The boundary the picture is about, and None for the whole project.
    /// A scope says where the reader stands rather than what the sources
    /// hold, so nothing outlives the reading that set it.
    pub scope: Option<ElementId>,
}

impl Default for Cut {
    fn default() -> Self {
        Self::whole()
    }
}

impl Cut {
    /// The picture as it first stands: the root box open over the first
    /// layer of the tree, every switch on, and no scope.
    #[must_use]
    pub fn whole() -> Self {
        Self {
            open: BTreeSet::from([ElementId::root()]),
            off: BTreeSet::new(),
            scope: None,
        }
    }

    /// Whether the picture shows what stands under one switch.
    #[must_use]
    pub fn is_on(&self, switch: &Switch) -> bool {
        !self.off.contains(switch)
    }

    /// Sets one switch.
    pub fn set(&mut self, switch: Switch, setting: Setting) {
        match setting {
            Setting::On => {
                self.off.remove(&switch);
            }
            Setting::Off => {
                self.off.insert(switch);
            }
        }
    }

    /// Sets every switch one analyzer offers in one act.
    pub fn set_analyzer(&mut self, board: &Switchboard, analyzer: &AnalyzerName, setting: Setting) {
        for switch in board.switches_of(analyzer) {
            self.set(switch.clone(), setting);
        }
    }

    /// Sets one kind of result across every analyzer offering it, in one
    /// act.
    pub fn set_kind(&mut self, board: &Switchboard, kind: ResultKind, setting: Setting) {
        for switch in board.switches().iter().filter(|switch| switch.kind == kind) {
            self.set(switch.clone(), setting);
        }
    }

    /// Whether one analyzer is wholly off: it offers at least one switch and
    /// every one of them is off. With an analyzer wholly off the picture is
    /// as if it had not run. An analyzer that offers nothing is never off.
    #[must_use]
    pub fn analyzer_is_off(&self, board: &Switchboard, analyzer: &AnalyzerName) -> bool {
        board.switches_of(analyzer).next().is_some()
            && board
                .switches_of(analyzer)
                .all(|switch| !self.is_on(switch))
    }

    /// Scopes the picture to one boundary, or - with None - back to the
    /// whole project. The frontier and the switches stand either way: a
    /// reader who scopes the picture keeps the cut they were reading it at.
    pub fn focus(&mut self, scope: Option<ElementId>) {
        self.scope = scope;
    }

    /// Opens one boundary, revealing exactly one layer: its direct
    /// contents, closed. Answers whether the cut changed: a boundary
    /// already open, a stub, and one holding nothing the switches let draw
    /// stay as they are.
    pub fn expand(&mut self, view: &BoundaryView, boundary: &ElementId) -> bool {
        if !view.openable.contains(boundary) {
            return false;
        }
        self.open.insert(boundary.clone());
        true
    }

    /// Closes one boundary back into a single box. The flags inside it stay
    /// latent, so reopening it restores the reading made there. Answers
    /// whether the cut changed, as [`Cut::expand`] does.
    pub fn collapse(&mut self, view: &BoundaryView, boundary: &ElementId) -> bool {
        if !view.open.contains(boundary) {
            return false;
        }
        self.open.remove(boundary);
        true
    }

    /// Opens one boundary and everything beneath it, down to the deepest
    /// frame. `graph` is the architecture the view was cut from: the walk
    /// must reach what the picture does not draw yet. Answers whether the
    /// picture changes; a stub refuses as it refuses every opening.
    pub fn expand_fully(
        &mut self,
        view: &BoundaryView,
        graph: &ArchitectureGraph,
        boundary: &ElementId,
    ) -> bool {
        if view.stubs.contains(boundary) {
            return false;
        }
        let mut subtree = BTreeSet::from([boundary.clone()]);
        let mut walking = vec![boundary.clone()];
        while let Some(frame) = walking.pop() {
            for child in graph.contents_of(&frame) {
                if subtree.insert(child.clone()) {
                    walking.push(child.clone());
                }
            }
        }
        if !view.openable.iter().any(|id| subtree.contains(id)) {
            return false;
        }
        // A flag on a childless element would open nothing, ever; only the
        // frames of the subtree join the frontier.
        self.open.extend(
            subtree
                .into_iter()
                .filter(|id| graph.contents_of(id).next().is_some()),
        );
        true
    }

    /// Opens every boundary the picture offers to open: the whole frontier
    /// steps one layer deeper. Answers whether the cut changed.
    pub fn expand_frontier(&mut self, view: &BoundaryView) -> bool {
        if view.openable.is_empty() {
            return false;
        }
        self.open.extend(view.openable.iter().cloned());
        true
    }

    /// Closes the innermost open boundaries - the ones holding no open
    /// boundary of their own - so the frontier steps one layer back.
    /// Answers whether the cut changed.
    pub fn collapse_frontier(&mut self, view: &BoundaryView) -> bool {
        let mut holding_open: BTreeSet<ElementId> = BTreeSet::new();
        for id in &view.open {
            for container in view.graph.ancestors_of(id) {
                if view.open.contains(container) {
                    holding_open.insert(container.clone());
                }
            }
        }
        let innermost: Vec<ElementId> = view
            .open
            .iter()
            .filter(|id| !holding_open.contains(*id))
            .cloned()
            .collect();
        if innermost.is_empty() {
            return false;
        }
        for id in &innermost {
            self.open.remove(id);
        }
        true
    }

    /// Whether an element draws a box of its own wherever the frontier lets
    /// it: always for a directory, a file, and a declaration no analyzer
    /// read, and for any other declaration while its switch is on.
    fn lets_draw(&self, element: &Element) -> bool {
        Switch::of_element(element).is_none_or(|switch| self.is_on(&switch))
    }

    /// The dependencies of a graph taking part in the picture: those with
    /// an origin switched on, and those with no origin at all.
    fn dependencies_taking_part<'g>(&self, graph: &'g ArchitectureGraph) -> Vec<&'g Relation> {
        graph
            .relations()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .filter(|relation| {
                let origins = graph.origins(relation);
                origins.is_empty()
                    || origins
                        .iter()
                        .any(|origin| self.is_on(&Switch::of_origin(origin)))
            })
            .collect()
    }

    /// An element as its box draws: a directory carrying only the marks
    /// switched on, anything else as the sources hold it.
    fn as_drawn(&self, element: &Element) -> Element {
        match element.kind() {
            ElementKind::Directory => Element::directory(
                element.id.clone(),
                element.name().clone(),
                element
                    .marks()
                    .iter()
                    .filter(|mark| self.is_on(&Switch::of_mark(mark)))
                    .cloned()
                    .collect(),
            ),
            ElementKind::File | ElementKind::Module | ElementKind::Type | ElementKind::Function => {
                element.clone()
            }
        }
    }
}

/// An architecture viewed at boundary level.
///
/// `graph` holds the boxes as they draw - a directory with the marks
/// switched on - the `Contains` nesting between them, and the rolled-up
/// `DependsOn` edges. It is a plain [`ArchitectureGraph`], so planning and
/// comparison apply to it unchanged.
///
/// The name of every element of `graph` is the name its box draws with: for
/// a folded box the names of its chain joined by `/`, top down, and for
/// every other box its own name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryView {
    pub graph: ArchitectureGraph,
    /// Every folded-away directory of the graph the view was cut from ->
    /// the box that stands for it, which carries the id of the deepest
    /// directory of its chain. It holds every chain of that graph, whether
    /// its box draws in this view or not.
    pub folded: BTreeMap<ElementId, ElementId>,
    /// Rolled-up `DependsOn` edge -> the concrete relations it aggregates.
    /// An edge that ends at a frame speaks about the frame's own code or the
    /// frame as a whole; the edges into its parts end at the parts.
    pub provenance: BTreeMap<Relation, BTreeSet<Relation>>,
    /// Concrete `DependsOn` relations taking part in the picture with an
    /// endpoint outside every drawn boundary; they appear in no rolled-up
    /// edge.
    pub unscoped: BTreeSet<Relation>,
    /// The boundaries standing open: drawn, on the cut's frontier, and not
    /// a stub, so the picture shows their direct contents.
    pub open: BTreeSet<ElementId>,
    /// The boundaries the reader can open: drawn, closed, not a stub, and
    /// holding something the switches let draw.
    pub openable: BTreeSet<ElementId>,
    /// The partners standing at the border of a scoped picture, each whole
    /// and closed. They open to nothing: a reader looks inside one by
    /// scoping the picture to it. Empty while the cut scopes to nothing.
    pub stubs: BTreeSet<ElementId>,
}

impl BoundaryView {
    /// Every concrete relation one rendered edge answers for: what the lens
    /// rolled into it. Acting on the rendered edge - severing it, annotating
    /// it - means acting on all of them: the reader addresses the connection
    /// between two boundaries, not one attachment of it. Answers empty for
    /// an edge this view does not draw.
    #[must_use]
    pub fn concrete_behind(&self, edge: &Relation) -> BTreeSet<Relation> {
        self.provenance.get(edge).cloned().unwrap_or_default()
    }
}

/// Cuts `graph` where the cut asks for.
pub fn boundary_view(graph: &ArchitectureGraph, cut: &Cut) -> Result<BoundaryView, LensError> {
    let folding = Folding::of(graph);
    let tree = Tree::of(graph, &folding);
    let dependencies: Vec<Dependency> = cut
        .dependencies_taking_part(graph)
        .into_iter()
        .map(|relation| Dependency::of(&tree, relation))
        .collect();
    let scoped = Scoped::of(&tree, cut.scope.as_ref(), &dependencies);
    let drawn = drawn_in(&tree, cut, scoped.as_ref());
    let boundaries = boundaries_of(&tree, &drawn, scoped.as_ref());

    let drawn_nodes = || tree.nodes().filter(|node| drawn[*node]);
    let visible: BTreeSet<ElementId> = drawn_nodes().map(|node| tree.id(node).clone()).collect();
    let stubs = scoped
        .as_ref()
        .map(|scoped| scoped.stub_ids(&tree))
        .unwrap_or_default();
    let (open, openable) = frontier_of(graph, cut, &visible, &stubs);

    let mut view = ArchitectureGraph::new();
    for node in drawn_nodes() {
        let element = tree.element(node.slot());
        let boxed = folding.boxes.get(&element.id).unwrap_or(element);
        view.add_element(cut.as_drawn(boxed))
            .expect("source elements are unique");
    }

    // Nesting between boundaries: each boundary attaches to the nearest
    // boundary strictly above it.
    let nesting: BTreeSet<Relation> = drawn_nodes()
        .filter_map(|node| {
            let above = boundaries[tree.parent(node)?]?;
            Some(Relation {
                from: tree.id(above).clone(),
                to: tree.id(node).clone(),
                kind: RelationKind::Contains,
            })
        })
        .collect();
    // A scoped picture is about the scope, so the dependencies that reach
    // neither into nor out of it never enter the roll-up at all.
    let concrete = dependencies.iter().filter(|dependency| {
        scoped
            .as_ref()
            .is_none_or(|scoped| scoped.touches(&tree, dependency))
    });
    let RolledUp {
        provenance,
        unscoped,
    } = roll_up(concrete, &tree, &boundaries);

    for relation in nesting.into_iter().chain(provenance.keys().cloned()) {
        view.add_relation(relation)?;
    }

    Ok(BoundaryView {
        graph: view,
        folded: folding.folded,
        provenance,
        unscoped,
        open,
        openable,
        stubs,
    })
}

/// Which nodes of the folded tree the picture draws.
fn drawn_in(tree: &Tree, cut: &Cut, scoped: Option<&Scoped>) -> Table<bool> {
    let root = scoped.map(|scoped| scoped.root);
    let mut open = tree.table(false);
    for node in cut.open.iter().filter_map(|id| tree.node(id)) {
        open[node] = true;
    }
    // Whether a boundary's direct contents show: the boundary sits on the
    // cut's frontier and its own place is exposed. A transparent boundary -
    // a declaration switched off - passes the question down from above: it
    // draws no box, so its contents stand wherever it stands. The scoped
    // root answers by its own flag alone: it is the root frame of the
    // picture, so the frontier above it stays out of the answer.
    let mut shows_contents = tree.table(false);
    let mut drawn = tree.table(false);
    for node in tree.top_down() {
        let exposed = tree
            .parent(node)
            .is_none_or(|parent| shows_contents[parent]);
        let rendered = cut.lets_draw(tree.element(node.slot()));
        shows_contents[node] = if root == Some(node) {
            open[node]
        } else if rendered {
            exposed && open[node]
        } else {
            exposed
        };
        let shown = rendered && exposed;
        drawn[node] = scoped.map_or(shown, |scoped| scoped.draws(node, shown));
    }
    drawn
}

/// The drawn box standing for each node of the folded tree: the nearest
/// drawn boundary at or above it, leaf or frame alike. None where no drawn
/// box stands for it.
fn boundaries_of(tree: &Tree, drawn: &Table<bool>, scoped: Option<&Scoped>) -> Table<Option<Node>> {
    let mut boundaries = tree.table(None);
    for node in tree.top_down() {
        boundaries[node] = match scoped {
            // Outside the scope only the stubs stand, and every element
            // behind one attaches to the stub that stands for it.
            Some(scoped) if !scoped.holds(node) => scoped.stub_of(node),
            // The scoped boundary is always drawn, so a climb that starts
            // inside the scope never leaves it.
            _ if drawn[node] => Some(node),
            _ => tree.parent(node).and_then(|parent| boundaries[parent]),
        };
    }
    boundaries
}

/// The boundaries of one picture standing open, and those the reader can
/// open, out of the boxes it draws. A stub is neither.
fn frontier_of(
    graph: &ArchitectureGraph,
    cut: &Cut,
    visible: &BTreeSet<ElementId>,
    stubs: &BTreeSet<ElementId>,
) -> (BTreeSet<ElementId>, BTreeSet<ElementId>) {
    let mut open = BTreeSet::new();
    let mut openable = BTreeSet::new();
    for id in visible.difference(stubs) {
        if cut.open.contains(id) {
            open.insert(id.clone());
        } else if reveals(graph, cut, id) {
            openable.insert(id.clone());
        }
    }
    (open, openable)
}

/// Whether opening a boundary would put anything new in the picture: it
/// holds an element the switches let draw, directly or behind transparent
/// intermediates alone. What sits behind a drawn child stays out of the
/// answer - that child arrives closed, and opening it is a step of its own.
fn reveals(graph: &ArchitectureGraph, cut: &Cut, id: &ElementId) -> bool {
    graph.contents_of(id).any(|child| {
        let rendered = graph
            .element(child)
            .is_some_and(|element| cut.lets_draw(element));
        rendered || reveals(graph, cut, child)
    })
}

/// How the directory chains of one graph fold, and the tree they leave: the
/// containment tree with every folded-away directory taken out and its one
/// child standing where it stood.
struct Folding {
    /// Every folded-away directory -> the deepest directory of its chain,
    /// whose id the chain's box carries.
    folded: BTreeMap<ElementId, ElementId>,
    /// The box of every chain as the sources hold it, keyed by its id: a
    /// directory named by the names of the whole chain joined by `/`, top
    /// down, and carrying the marks of all of them.
    boxes: BTreeMap<ElementId, Element>,
    /// The containment parent of every element of the folded tree.
    parents: BTreeMap<ElementId, ElementId>,
}

impl Folding {
    fn of(graph: &ArchitectureGraph) -> Self {
        let is_directory = |id: &ElementId| {
            graph
                .element(id)
                .is_some_and(|element| element.kind() == ElementKind::Directory)
        };
        let root = ElementId::root();
        // One step of folding: a directory, never the root, whose whole
        // content is one directory.
        let into: BTreeMap<&ElementId, &ElementId> = graph
            .elements()
            .map(|element| &element.id)
            .filter(|upper| **upper != root && is_directory(upper))
            .filter_map(|upper| {
                let mut contents = graph.contents_of(upper);
                match (contents.next(), contents.next()) {
                    (Some(only), None) if is_directory(only) => Some((upper, only)),
                    _ => None,
                }
            })
            .collect();

        let mut folded = BTreeMap::new();
        for upper in into.keys() {
            let mut deepest = *upper;
            while let Some(next) = into.get(deepest) {
                deepest = *next;
            }
            folded.insert((*upper).clone(), deepest.clone());
        }

        let mut boxes = BTreeMap::new();
        for deepest in folded.values().collect::<BTreeSet<_>>() {
            let mut chain = vec![deepest];
            let mut lowest = deepest;
            while let Some(upper) = graph
                .container_of(lowest)
                .filter(|upper| folded.contains_key(*upper))
            {
                chain.push(upper);
                lowest = upper;
            }
            let elements: Vec<&Element> = chain
                .iter()
                .rev()
                .filter_map(|id| graph.element(id))
                .collect();
            let name = elements
                .iter()
                .map(|element| element.name().as_str())
                .collect::<Vec<_>>()
                .join("/");
            let marks = elements
                .iter()
                .flat_map(|element| element.marks())
                .cloned()
                .collect();
            boxes.insert(
                deepest.clone(),
                Element::directory(
                    deepest.clone(),
                    ElementName::new(name).expect("a chain of named directories has a name"),
                    marks,
                ),
            );
        }

        let parents = graph
            .elements()
            .map(|element| &element.id)
            .filter(|child| !folded.contains_key(*child))
            .filter_map(|child| {
                let mut above = graph.container_of(child)?;
                while folded.contains_key(above) {
                    above = graph.container_of(above)?;
                }
                Some((child.clone(), above.clone()))
            })
            .collect();

        Self {
            folded,
            boxes,
            parents,
        }
    }

    /// The element of the folded tree that stands for one element of the
    /// graph: the box of its chain for a folded-away directory, and the
    /// element itself for everything else.
    fn box_of<'i>(&'i self, id: &'i ElementId) -> &'i ElementId {
        self.folded.get(id).unwrap_or(id)
    }
}

/// The place of one element of a graph in the tables of its [`Tree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot(usize);

/// The slot of an element of the folded tree: any element but a
/// folded-away directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Node(usize);

impl Node {
    fn slot(self) -> Slot {
        Slot(self.0)
    }
}

/// One value for every node of a [`Tree`].
struct Table<T>(Vec<T>);

impl<T> Index<Node> for Table<T> {
    type Output = T;

    fn index(&self, node: Node) -> &T {
        &self.0[node.0]
    }
}

impl<T> IndexMut<Node> for Table<T> {
    fn index_mut(&mut self, node: Node) -> &mut T {
        &mut self.0[node.0]
    }
}

/// The folded tree of one graph laid out in tables, so that what one cut
/// asks of an element costs one lookup. The slots follow the graph's id
/// order.
struct Tree<'g> {
    elements: Vec<&'g Element>,
    slots: HashMap<&'g ElementId, Slot>,
    /// Slot -> the node standing for the element in it, which is the
    /// element itself for everything but a folded-away directory.
    boxes: Vec<Node>,
    parents: Table<Option<Node>>,
    /// Every node, each before everything below it, so that the subtree of
    /// a node is the run of `spans[node]` nodes from `positions[node]` on.
    walk: Vec<Node>,
    positions: Table<usize>,
    spans: Table<usize>,
}

impl<'g> Tree<'g> {
    fn of(graph: &'g ArchitectureGraph, folding: &Folding) -> Self {
        let elements: Vec<&Element> = graph.elements().collect();
        let slots: HashMap<&ElementId, Slot> = elements
            .iter()
            .enumerate()
            .map(|(slot, element)| (&element.id, Slot(slot)))
            .collect();
        let boxes: Vec<Node> = elements
            .iter()
            .map(|element| Node(slots[folding.box_of(&element.id)].0))
            .collect();
        let mut parents = Table(vec![None; elements.len()]);
        let mut children: Table<Vec<Node>> = Table(vec![Vec::new(); elements.len()]);
        let mut roots = Vec::new();
        for node in nodes_of(&boxes) {
            match folding.parents.get(&elements[node.0].id) {
                Some(parent) => {
                    let parent = boxes[slots[parent].0];
                    parents[node] = Some(parent);
                    children[parent].push(node);
                }
                None => roots.push(node),
            }
        }

        let mut walk = Vec::new();
        let mut walking = roots;
        while let Some(node) = walking.pop() {
            walk.push(node);
            walking.extend(children[node].iter().copied());
        }
        let mut positions = Table(vec![0; elements.len()]);
        for (position, node) in walk.iter().enumerate() {
            positions[*node] = position;
        }
        let mut spans = Table(vec![1; elements.len()]);
        for node in walk.iter().rev() {
            if let Some(parent) = parents[*node] {
                spans[parent] += spans[*node];
            }
        }

        Self {
            elements,
            slots,
            boxes,
            parents,
            walk,
            positions,
            spans,
        }
    }

    /// A table holding one value for every node.
    fn table<T: Clone>(&self, value: T) -> Table<T> {
        Table(vec![value; self.elements.len()])
    }

    /// The slot of an element; None for an id the graph does not hold.
    fn slot(&self, id: &ElementId) -> Option<Slot> {
        self.slots.get(id).copied()
    }

    /// The node of an element of the folded tree; None for a folded-away
    /// directory and for an id the graph does not hold.
    fn node(&self, id: &ElementId) -> Option<Node> {
        let slot = self.slot(id)?;
        let node = self.box_of(slot);
        (node.slot() == slot).then_some(node)
    }

    fn element(&self, slot: Slot) -> &'g Element {
        self.elements[slot.0]
    }

    fn id(&self, node: Node) -> &'g ElementId {
        &self.element(node.slot()).id
    }

    /// The node that stands for one element: the box of its chain for a
    /// folded-away directory, and the element itself for everything else.
    fn box_of(&self, slot: Slot) -> Node {
        self.boxes[slot.0]
    }

    fn parent(&self, node: Node) -> Option<Node> {
        self.parents[node]
    }

    /// Every node, in id order.
    fn nodes(&self) -> impl Iterator<Item = Node> {
        nodes_of(&self.boxes)
    }

    /// Every node, each before everything below it.
    fn top_down(&self) -> impl Iterator<Item = Node> {
        self.walk.iter().copied()
    }

    /// Whether `lower` stands somewhere below `upper`.
    fn holds_below(&self, upper: Node, lower: Node) -> bool {
        let (start, at) = (self.positions[upper], self.positions[lower]);
        start < at && at < start + self.spans[upper]
    }
}

/// The nodes among the boxes of every slot: the slots standing for
/// themselves, in slot order.
fn nodes_of(boxes: &[Node]) -> impl Iterator<Item = Node> {
    boxes
        .iter()
        .enumerate()
        .filter(|(slot, node)| node.0 == *slot)
        .map(|(_, node)| *node)
}

/// One dependency taking part in the picture, with the slots of its ends.
struct Dependency<'g> {
    relation: &'g Relation,
    from: Slot,
    to: Slot,
}

impl<'g> Dependency<'g> {
    fn of(tree: &Tree, relation: &'g Relation) -> Self {
        let slot = |id| {
            tree.slot(id)
                .expect("both ends of a relation are in its graph")
        };
        Self {
            relation,
            from: slot(&relation.from),
            to: slot(&relation.to),
        }
    }
}

/// The picture one scope narrows to: the scoped boundary with everything
/// inside it, and one closed stub per partner at its border.
struct Scoped {
    /// The scoped boundary, which is the root frame of the picture.
    root: Node,
    /// Whether a node stands inside the scope: the root and everything
    /// below it. A folded-away directory stands inside the scope wherever
    /// its box does.
    inside: Table<bool>,
    /// The stub each node outside the scope stands as: the topmost node
    /// above it - itself, where nothing is above it - that does not contain
    /// the scope. That is the largest box disjoint from the scope. None for
    /// a node that contains the scope: every box that would stand for it
    /// would hold the picture's own root.
    stubs_of: Table<Option<Node>>,
    stubs: Table<bool>,
}

impl Scoped {
    /// What a cut scopes the picture to, and None while it scopes to nothing
    /// or names an element this graph does not hold. A scope naming a
    /// folded-away directory is a scope on the box of its chain.
    /// `dependencies` are the dependencies taking part in the picture; only
    /// they make partners.
    fn of(tree: &Tree, scope: Option<&ElementId>, dependencies: &[Dependency]) -> Option<Self> {
        let root = tree.box_of(tree.slot(scope?)?);
        let mut inside = tree.table(false);
        for node in tree.nodes() {
            inside[node] = node == root || tree.holds_below(root, node);
        }
        // The picture draws no boundary that contains the root: no box
        // disjoint from the root can stand for one.
        let contains_the_root = |node| tree.holds_below(node, root);
        let mut stubs_of = tree.table(None);
        for node in tree.top_down() {
            stubs_of[node] = if contains_the_root(node) {
                None
            } else {
                match tree.parent(node) {
                    Some(parent) if !contains_the_root(parent) => stubs_of[parent],
                    _ => Some(node),
                }
            };
        }
        let mut scoped = Self {
            root,
            inside,
            stubs_of,
            stubs: tree.table(false),
        };
        let stubs: Vec<Node> = dependencies
            .iter()
            .filter_map(|dependency| scoped.partner(tree, dependency))
            .filter_map(|partner| scoped.stub_of(partner))
            .collect();
        for stub in stubs {
            scoped.stubs[stub] = true;
        }
        Some(scoped)
    }

    /// Whether a node stands inside the scope.
    fn holds(&self, node: Node) -> bool {
        self.inside[node]
    }

    /// The node one dependency reaches outside the scope while its other end
    /// stands inside it. A dependency wholly inside the scope, and one
    /// wholly outside it, answer None.
    fn partner(&self, tree: &Tree, dependency: &Dependency) -> Option<Node> {
        let (from, to) = (tree.box_of(dependency.from), tree.box_of(dependency.to));
        match (self.holds(from), self.holds(to)) {
            (true, false) => Some(to),
            (false, true) => Some(from),
            _ => None,
        }
    }

    /// The stub one node outside the scope stands as.
    fn stub_of(&self, node: Node) -> Option<Node> {
        self.stubs_of[node]
    }

    fn stub_ids(&self, tree: &Tree) -> BTreeSet<ElementId> {
        tree.nodes()
            .filter(|node| self.stubs[*node])
            .map(|node| tree.id(node).clone())
            .collect()
    }

    /// Whether the picture draws one node. `shown` is what the cut alone
    /// says about it: inside the scope that answer stands unchanged, the
    /// scoped boundary and the stubs stand whatever it says, and outside
    /// the scope the stubs stand alone.
    fn draws(&self, node: Node, shown: bool) -> bool {
        node == self.root || self.stubs[node] || (shown && self.holds(node))
    }

    /// Whether one dependency reaches into the scope.
    fn touches(&self, tree: &Tree, dependency: &Dependency) -> bool {
        self.holds(tree.box_of(dependency.from)) || self.holds(tree.box_of(dependency.to))
    }
}

/// Every dependency of one cut, gathered from the concrete relations.
struct RolledUp {
    provenance: BTreeMap<Relation, BTreeSet<Relation>>,
    unscoped: BTreeSet<Relation>,
}

/// Rolls concrete dependencies up to the boundaries that carry them. The
/// dependencies are what the picture is drawn from: the ones taking part in
/// it, and in a scoped picture only those that reach into its scope.
/// `boundaries` holds the drawn box standing for every node.
///
/// Each endpoint resolves to the nearest drawn boundary above it, leaf or
/// frame alike. A relation whose two resolved boundaries stand in
/// containment - the same boundary, or one holding the other - is the outer
/// boundary's internal wiring: a frame talking to its own part is
/// implementation, not architecture, so the relation is dropped. The one
/// relation kept is a dependency on the directory that draws as the frame
/// around its start: it names the frame itself, not something inside it.
fn roll_up<'d, 'g: 'd>(
    dependencies: impl Iterator<Item = &'d Dependency<'g>>,
    tree: &Tree,
    boundaries: &Table<Option<Node>>,
) -> RolledUp {
    let mut edges: BTreeMap<(Node, Node), Vec<&Relation>> = BTreeMap::new();
    let mut unscoped = Vec::new();
    for dependency in dependencies {
        let (Some(from), Some(to)) = (
            boundaries[tree.box_of(dependency.from)],
            boundaries[tree.box_of(dependency.to)],
        ) else {
            unscoped.push(dependency.relation);
            continue;
        };
        let frame_around_start = tree.holds_below(to, from);
        let names_its_frame = frame_around_start
            && tree.box_of(dependency.to) == to
            && tree.element(dependency.to).kind() == ElementKind::Directory;
        let inside_one_box = from == to || frame_around_start || tree.holds_below(from, to);
        if inside_one_box && !names_its_frame {
            continue;
        }
        edges
            .entry((from, to))
            .or_default()
            .push(dependency.relation);
    }
    let provenance = edges
        .into_iter()
        .map(|((from, to), relations)| {
            let edge = Relation {
                from: tree.id(from).clone(),
                to: tree.id(to).clone(),
                kind: RelationKind::DependsOn,
            };
            (edge, relations.into_iter().cloned().collect())
        })
        .collect();
    RolledUp {
        provenance,
        unscoped: unscoped.into_iter().cloned().collect(),
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LensError {
    #[error("the rolled-up view is inconsistent")]
    Inconsistent {
        #[from]
        source: GraphError,
    },
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::{Colour, ElementName, MarkLabel, PackageName};

    use super::*;

    const RUST: &str = "Rust";
    const GO: &str = "Go";

    fn id(text: &str) -> ElementId {
        ElementId::new(text).unwrap()
    }

    fn ids<const N: usize>(texts: [&str; N]) -> BTreeSet<ElementId> {
        texts.into_iter().map(id).collect()
    }

    fn analyzer(name: &str) -> AnalyzerName {
        AnalyzerName::new(name).unwrap()
    }

    fn switch(analyzer_name: &str, kind: ResultKind) -> Switch {
        Switch {
            analyzer: analyzer(analyzer_name),
            kind,
        }
    }

    fn mark(analyzer_name: &str, package: &str) -> Mark {
        Mark {
            analyzer: analyzer(analyzer_name),
            label: MarkLabel::new(format!("{analyzer_name} package")).unwrap(),
            package: PackageName::new(package).unwrap(),
            colour: Colour {
                red: 0,
                green: 0,
                blue: 0,
            },
        }
    }

    /// The last segment of a path, or the name a declaration id ends in.
    fn name_of(text: &str) -> ElementName {
        ElementName::new(text.rsplit(['/', ':']).next().unwrap()).unwrap()
    }

    fn dependency(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::DependsOn,
        }
    }

    fn containment(from: &str, to: &str) -> Relation {
        Relation {
            from: id(from),
            to: id(to),
            kind: RelationKind::Contains,
        }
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

    fn add_marked_directory<const N: usize>(
        graph: &mut ArchitectureGraph,
        parent: &str,
        path: &str,
        marks: [Mark; N],
    ) {
        add_inside(
            graph,
            parent,
            Element::directory(id(path), name_of(path), BTreeSet::from(marks)),
        );
    }

    fn add_directory(graph: &mut ArchitectureGraph, parent: &str, path: &str) {
        add_marked_directory(graph, parent, path, []);
    }

    fn add_file(graph: &mut ArchitectureGraph, parent: &str, path: &str) {
        add_inside(graph, parent, Element::file(id(path), name_of(path), None));
    }

    /// A declaration the named analyzer read, or a plan added where None.
    fn add_declaration(
        graph: &mut ArchitectureGraph,
        parent: &str,
        text: &str,
        kind: DeclarationKind,
        analyzer_name: Option<&str>,
    ) {
        add_inside(
            graph,
            parent,
            Element::declaration(id(text), name_of(text), kind, analyzer_name.map(analyzer)),
        );
    }

    fn import(graph: &mut ArchitectureGraph, from: &str, to: &str, analyzer_name: &str) {
        graph
            .record_dependency(
                id(from),
                id(to),
                DependencyOrigin {
                    analyzer: analyzer(analyzer_name),
                    kind: DependencyKind::Import,
                },
            )
            .unwrap();
    }

    fn declare(graph: &mut ArchitectureGraph, from: &str, to: &str, analyzer_name: &str) {
        graph
            .record_dependency(
                id(from),
                id(to),
                DependencyOrigin {
                    analyzer: analyzer(analyzer_name),
                    kind: DependencyKind::Declared,
                },
            )
            .unwrap();
    }

    /// A fresh cut with the named boundaries opened as well.
    fn opened<const N: usize>(open: [&str; N]) -> Cut {
        let mut cut = Cut::whole();
        cut.open.extend(open.into_iter().map(id));
        cut
    }

    /// A cut scoped to one boundary, with the named boundaries opened.
    fn scoped<const N: usize>(scope: &str, open: [&str; N]) -> Cut {
        let mut cut = opened(open);
        cut.focus(Some(id(scope)));
        cut
    }

    /// The cut switched off wholly: every switch the graph offers is off.
    fn all_off<const N: usize>(graph: &ArchitectureGraph, open: [&str; N]) -> Cut {
        let board = Switchboard::of(graph);
        let mut cut = opened(open);
        for analyzer in board.analyzers() {
            cut.set_analyzer(&board, analyzer, Setting::Off);
        }
        cut
    }

    /// Every boundary one view draws.
    fn drawn(view: &BoundaryView) -> BTreeSet<ElementId> {
        view.graph
            .elements()
            .map(|element| element.id.clone())
            .collect()
    }

    fn draws_edge(view: &BoundaryView, edge: &Relation) -> bool {
        view.graph.holds(edge)
    }

    /// . ⊃ {a ⊃ {a/lib ⊃ a/lib/util.rs, a/beside.rs},
    ///      b ⊃ {b/lib.rs, b/beside.rs}}
    ///
    /// a and b carry a Rust mark each, and a/lib/util.rs imports b/lib.rs.
    /// The two beside files hold nothing and depend on nothing: they stand
    /// beside the deeper entries as plain structure.
    fn fixture() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                ElementId::root(),
                name_of("."),
                BTreeSet::new(),
            ))
            .unwrap();
        add_marked_directory(&mut graph, ".", "a", [mark(RUST, "a")]);
        add_directory(&mut graph, "a", "a/lib");
        add_file(&mut graph, "a/lib", "a/lib/util.rs");
        add_file(&mut graph, "a", "a/beside.rs");
        add_marked_directory(&mut graph, ".", "b", [mark(RUST, "b")]);
        add_file(&mut graph, "b", "b/lib.rs");
        add_file(&mut graph, "b", "b/beside.rs");
        import(&mut graph, "a/lib/util.rs", "b/lib.rs", RUST);
        graph
    }

    /// The fixture with one Rust function written in each file of a.
    fn fixture_with_items() -> ArchitectureGraph {
        let mut graph = fixture();
        for (file, item) in [
            ("a/beside.rs", "a/beside.rs#function:near"),
            ("a/lib/util.rs", "a/lib/util.rs#function:go"),
        ] {
            add_declaration(
                &mut graph,
                file,
                item,
                DeclarationKind::Function,
                Some(RUST),
            );
        }
        graph
    }

    /// The fixture with a manifest in a declaring a dependency on b as a
    /// whole.
    fn fixture_with_a_manifest() -> ArchitectureGraph {
        let mut graph = fixture();
        add_file(&mut graph, "a", "a/Cargo.toml");
        declare(&mut graph, "a/Cargo.toml", "b", RUST);
        graph
    }

    /// The fixture with a method inside a type: `a/beside.rs` ⊃
    /// `a/beside.rs#type:Config` ⊃ `a/beside.rs#function:Config::load`, the
    /// method importing `b/lib.rs`.
    fn fixture_with_a_method() -> ArchitectureGraph {
        let mut graph = fixture();
        add_declaration(
            &mut graph,
            "a/beside.rs",
            "a/beside.rs#type:Config",
            DeclarationKind::Type,
            Some(RUST),
        );
        add_declaration(
            &mut graph,
            "a/beside.rs#type:Config",
            "a/beside.rs#function:Config::load",
            DeclarationKind::Function,
            Some(RUST),
        );
        import(
            &mut graph,
            "a/beside.rs#function:Config::load",
            "b/lib.rs",
            RUST,
        );
        graph
    }

    /// The fixture with b/lib.rs holding a function and an inline module,
    /// and a/lib/util.rs importing the function besides the file.
    fn fixture_reaching_into_a_file() -> ArchitectureGraph {
        let mut graph = fixture();
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#function:go",
            DeclarationKind::Function,
            Some(RUST),
        );
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#module:inner",
            DeclarationKind::Module,
            Some(RUST),
        );
        import(&mut graph, "a/lib/util.rs", "b/lib.rs#function:go", RUST);
        graph
    }

    /// The fixture with a directory beside a/lib, a function in b/lib.rs,
    /// and a Go directory beside a and b:
    ///
    /// . ⊃ {a ⊃ {a/lib ⊃ a/lib/util.rs, a/beside.rs, a/other ⊃ a/other/deep.rs},
    ///      b ⊃ {b/lib.rs ⊃ b/lib.rs#function:deep, b/beside.rs},
    ///      c ⊃ c/lib.go}
    ///
    /// a/lib/util.rs imports b/lib.rs, b/lib.rs#function:deep and
    /// a/other/deep.rs; c/lib.go imports a/lib/util.rs, read by Go; b/lib.rs
    /// imports c/lib.go.
    fn neighbourhood() -> ArchitectureGraph {
        let mut graph = fixture();
        add_directory(&mut graph, "a", "a/other");
        add_file(&mut graph, "a/other", "a/other/deep.rs");
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#function:deep",
            DeclarationKind::Function,
            Some(RUST),
        );
        add_marked_directory(&mut graph, ".", "c", [mark(GO, "c")]);
        add_file(&mut graph, "c", "c/lib.go");
        import(&mut graph, "a/lib/util.rs", "b/lib.rs#function:deep", RUST);
        import(&mut graph, "a/lib/util.rs", "a/other/deep.rs", RUST);
        import(&mut graph, "c/lib.go", "a/lib/util.rs", GO);
        import(&mut graph, "b/lib.rs", "c/lib.go", RUST);
        graph
    }

    /// The fixture with a Go type no file holds, importing b/lib.rs.
    fn fixture_with_a_stray() -> ArchitectureGraph {
        let mut graph = fixture();
        graph
            .add_element(Element::declaration(
                id("stray.go#type:Stray"),
                name_of("stray.go#type:Stray"),
                DeclarationKind::Type,
                Some(analyzer(GO)),
            ))
            .unwrap();
        import(&mut graph, "stray.go#type:Stray", "b/lib.rs", GO);
        graph
    }

    #[test]
    fn a_fresh_cut_opens_the_root_and_switches_nothing_off() {
        let cut = Cut::whole();
        assert_eq!(cut.open, BTreeSet::from([ElementId::root()]));
        assert!(cut.off.is_empty());
        assert_eq!(cut.scope, None);
    }

    #[test]
    fn a_fresh_cut_draws_the_root_box_around_the_first_layer_of_the_tree() {
        let view = boundary_view(&fixture(), &Cut::whole()).unwrap();
        assert_eq!(drawn(&view), ids([".", "a", "b"]));
        assert!(draws_edge(&view, &containment(".", "a")));
        assert!(draws_edge(&view, &containment(".", "b")));
    }

    #[test]
    fn dependencies_between_files_roll_up_to_the_closed_directories_holding_them() {
        let view = boundary_view(&fixture(), &Cut::whole()).unwrap();
        let rolled = dependency("a", "b");
        assert!(draws_edge(&view, &rolled));
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([dependency("a/lib/util.rs", "b/lib.rs")])
        );
    }

    #[test]
    fn dependencies_within_one_box_disappear_from_the_view() {
        let mut graph = fixture();
        import(&mut graph, "a/lib/util.rs", "a/beside.rs", RUST);
        let view = boundary_view(&graph, &Cut::whole()).unwrap();
        assert_eq!(
            view.provenance.len(),
            1,
            "only the edge between the two directories remains"
        );
    }

    #[test]
    fn boxes_nest_under_their_nearest_enclosing_box() {
        let view = boundary_view(&fixture(), &opened(["a", "a/lib"])).unwrap();
        assert!(draws_edge(&view, &containment("a/lib", "a/lib/util.rs")));
        assert!(draws_edge(&view, &containment("a", "a/lib")));
    }

    #[test]
    fn a_frames_own_dependencies_attach_to_the_frame_itself() {
        let view = boundary_view(
            &fixture_with_items(),
            &opened(["a", "a/lib", "a/lib/util.rs", "b"]),
        )
        .unwrap();

        let rolled = dependency("a/lib/util.rs", "b/lib.rs");
        assert!(draws_edge(&view, &rolled));
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([dependency("a/lib/util.rs", "b/lib.rs")])
        );
    }

    #[test]
    fn a_view_holds_no_elements_beyond_the_sources() {
        let graph = fixture_with_items();
        let view = boundary_view(&graph, &opened(["a", "a/lib", "a/lib/util.rs", "b"])).unwrap();

        for element in view.graph.elements() {
            assert!(
                graph.element(&element.id).is_some(),
                "{} exists in no source graph",
                element.id
            );
        }
    }

    #[test]
    fn a_dependency_from_a_frame_to_its_own_part_stays_inside_it() {
        let mut graph = fixture_with_items();
        import(
            &mut graph,
            "a/lib/util.rs",
            "a/lib/util.rs#function:go",
            RUST,
        );
        let view = boundary_view(&graph, &opened(["a", "a/lib", "a/lib/util.rs"])).unwrap();

        assert!(
            !view
                .provenance
                .contains_key(&dependency("a/lib/util.rs", "a/lib/util.rs#function:go")),
            "a frame talking to its own part is implementation, not architecture"
        );
    }

    #[test]
    fn a_dependency_from_a_part_to_its_own_frame_stays_inside_it() {
        let mut graph = fixture_with_items();
        import(
            &mut graph,
            "a/lib/util.rs#function:go",
            "a/lib/util.rs",
            RUST,
        );
        let view = boundary_view(&graph, &opened(["a", "a/lib", "a/lib/util.rs"])).unwrap();

        assert!(
            !view
                .provenance
                .contains_key(&dependency("a/lib/util.rs#function:go", "a/lib/util.rs"))
        );
    }

    #[test]
    fn a_dependency_naming_a_frame_as_a_whole_attaches_to_that_frame() {
        let view = boundary_view(&fixture_with_a_manifest(), &opened(["a", "b"])).unwrap();

        let rolled = dependency("a/Cargo.toml", "b");
        assert!(
            draws_edge(&view, &rolled),
            "the open frame takes the attachment like any other box"
        );
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([dependency("a/Cargo.toml", "b")])
        );
    }

    #[test]
    fn a_dependency_on_a_box_holds_whether_the_box_is_open_or_collapsed() {
        let graph = fixture_with_a_manifest();
        let edge = dependency("a/Cargo.toml", "b");

        let open = boundary_view(&graph, &opened(["a", "b"])).unwrap();
        assert!(
            draws_edge(&open, &edge),
            "an open frame takes the attachment on its border"
        );

        let collapsed = boundary_view(&graph, &opened(["a"])).unwrap();
        assert!(
            draws_edge(&collapsed, &edge),
            "a collapsed directory is a single box, and the same edge holds"
        );
    }

    #[test]
    fn a_dependency_into_a_closed_frames_content_attaches_to_the_frame() {
        let view = boundary_view(
            &fixture_reaching_into_a_file(),
            &opened(["a", "a/lib", "b"]),
        )
        .unwrap();

        let rolled = dependency("a/lib/util.rs", "b/lib.rs");
        assert!(draws_edge(&view, &rolled));
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([
                dependency("a/lib/util.rs", "b/lib.rs"),
                dependency("a/lib/util.rs", "b/lib.rs#function:go"),
            ]),
            "the dependency into the file's content and the one on the file \
             itself share the one edge into it"
        );
    }

    #[test]
    fn an_edge_into_a_frame_answers_for_its_own_code_and_the_frame_as_a_whole() {
        let view = boundary_view(
            &fixture_reaching_into_a_file(),
            &opened(["a", "a/lib", "b"]),
        )
        .unwrap();

        assert_eq!(
            view.concrete_behind(&dependency("a/lib/util.rs", "b/lib.rs")),
            BTreeSet::from([
                dependency("a/lib/util.rs", "b/lib.rs"),
                dependency("a/lib/util.rs", "b/lib.rs#function:go"),
            ]),
            "the dependency on the whole file and the one into its content \
             answer as the one connection they draw as"
        );
    }

    #[test]
    fn opening_a_file_shows_the_declarations_written_in_it() {
        let mut graph = fixture();
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#type:Thing",
            DeclarationKind::Type,
            Some(RUST),
        );
        import(&mut graph, "a/lib/util.rs", "b/lib.rs#type:Thing", RUST);
        let view = boundary_view(&graph, &opened(["a", "a/lib", "b", "b/lib.rs"])).unwrap();

        assert!(view.graph.element(&id("b/lib.rs#type:Thing")).is_some());
        assert!(draws_edge(
            &view,
            &dependency("a/lib/util.rs", "b/lib.rs#type:Thing")
        ));
    }

    #[test]
    fn a_dependency_outside_every_drawn_box_is_reported_as_unscoped() {
        let mut cut = Cut::whole();
        cut.set(switch(GO, ResultKind::Types), Setting::Off);
        let view = boundary_view(&fixture_with_a_stray(), &cut).unwrap();

        assert_eq!(
            view.unscoped,
            BTreeSet::from([dependency("stray.go#type:Stray", "b/lib.rs")]),
            "the switched-off type stands in no drawn box at all"
        );
    }

    #[test]
    fn a_dependency_from_an_element_nothing_contains_rolls_up_like_any_other() {
        let view = boundary_view(&fixture_with_a_stray(), &Cut::whole()).unwrap();

        let rolled = dependency("stray.go#type:Stray", "b");
        assert!(draws_edge(&view, &rolled));
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([dependency("stray.go#type:Stray", "b/lib.rs")])
        );
        assert!(view.unscoped.is_empty());
    }

    #[test]
    fn expanding_a_box_opens_exactly_one_layer() {
        let graph = fixture_with_items();
        let mut cut = Cut::whole();

        let view = boundary_view(&graph, &cut).unwrap();
        assert!(cut.expand(&view, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib")).is_some());
        assert!(
            view.graph.element(&id("a/lib/util.rs")).is_none(),
            "the children arrive closed; opening each is a step of its own"
        );
        assert!(
            view.graph.element(&id("b/lib.rs")).is_none(),
            "the directory beside it stays whole"
        );

        assert!(cut.expand(&view, &id("a/lib")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib/util.rs")).is_some());
        assert!(
            view.graph
                .element(&id("a/lib/util.rs#function:go"))
                .is_none()
        );
        assert!(
            !cut.expand(&view, &id("a/lib")),
            "an open box opens no further"
        );
    }

    #[test]
    fn a_closed_box_stands_as_a_single_box_beside_open_ones() {
        let view = boundary_view(&fixture(), &opened(["b"])).unwrap();

        assert!(view.graph.element(&id("a/lib")).is_none());
        assert!(
            view.graph.element(&id("b/lib.rs")).is_some(),
            "the directory beside it keeps its contents"
        );
        assert!(draws_edge(&view, &dependency("a", "b/lib.rs")));
    }

    #[test]
    fn an_open_flag_under_a_closed_box_leaves_its_contents_hidden() {
        let view = boundary_view(&fixture_with_items(), &opened(["a/lib"])).unwrap();

        assert!(view.graph.element(&id("a/lib")).is_none());
        assert!(
            view.graph.element(&id("a/lib/util.rs")).is_none(),
            "nothing below a closed box reaches the picture"
        );
        assert!(
            view.graph
                .element(&id("a/lib/util.rs#function:go"))
                .is_none()
        );
    }

    #[test]
    fn reopening_a_box_restores_the_openings_made_inside_it() {
        let graph = fixture();
        let mut cut = Cut::whole();

        let view = boundary_view(&graph, &cut).unwrap();
        assert!(cut.expand(&view, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(cut.expand(&view, &id("a/lib")));

        let view = boundary_view(&graph, &cut).unwrap();
        assert!(cut.collapse(&view, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib")).is_none());

        assert!(cut.expand(&view, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(
            view.graph.element(&id("a/lib/util.rs")).is_some(),
            "the flag on a/lib stayed latent through the closing"
        );
    }

    #[test]
    fn edges_reattach_to_the_boxes_the_reader_opens() {
        let mut graph = fixture();
        add_directory(&mut graph, ".", "c");
        add_file(&mut graph, "c", "c/util.rs");
        import(&mut graph, "c/util.rs", "b/lib.rs", RUST);

        let view = boundary_view(&graph, &opened(["a", "a/lib"])).unwrap();

        assert_eq!(
            view.provenance[&dependency("a/lib/util.rs", "b")],
            BTreeSet::from([dependency("a/lib/util.rs", "b/lib.rs")]),
            "the opened directory answers with the file the dependency leaves"
        );
        assert_eq!(
            view.provenance[&dependency("c", "b")],
            BTreeSet::from([dependency("c/util.rs", "b/lib.rs")]),
            "the same kind of dependency stays rolled up in the directory beside it"
        );
    }

    #[test]
    fn opening_a_type_reveals_its_methods_one_layer_down() {
        let graph = fixture_with_a_method();
        let mut cut = opened(["a", "a/beside.rs"]);
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/beside.rs#type:Config")).is_some());
        assert!(
            view.graph
                .element(&id("a/beside.rs#function:Config::load"))
                .is_none(),
            "a type with methods arrives closed, as every box does"
        );

        assert!(cut.expand(&view, &id("a/beside.rs#type:Config")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(
            view.graph
                .element(&id("a/beside.rs#function:Config::load"))
                .is_some()
        );
    }

    #[test]
    fn switching_functions_off_reattaches_their_dependencies_to_the_file() {
        let mut cut = opened(["a", "a/lib", "b", "b/lib.rs"]);
        cut.set(switch(RUST, ResultKind::Functions), Setting::Off);
        let view = boundary_view(&fixture_reaching_into_a_file(), &cut).unwrap();

        assert!(view.graph.element(&id("b/lib.rs#function:go")).is_none());
        assert!(
            view.provenance[&dependency("a/lib/util.rs", "b/lib.rs")]
                .contains(&dependency("a/lib/util.rs", "b/lib.rs#function:go")),
            "the dependency into the switched-off function speaks through its file"
        );
    }

    #[test]
    fn switching_functions_off_pools_a_methods_dependencies_in_its_type() {
        let mut cut = opened(["a", "a/beside.rs", "a/beside.rs#type:Config"]);
        cut.set(switch(RUST, ResultKind::Functions), Setting::Off);
        let view = boundary_view(&fixture_with_a_method(), &cut).unwrap();

        assert!(
            view.graph
                .element(&id("a/beside.rs#function:Config::load"))
                .is_none()
        );
        let rolled = dependency("a/beside.rs#type:Config", "b");
        assert!(
            draws_edge(&view, &rolled),
            "the switched-off method hands its dependency to the type that holds it"
        );
        assert_eq!(
            view.provenance[&rolled],
            BTreeSet::from([dependency("a/beside.rs#function:Config::load", "b/lib.rs")])
        );
    }

    #[test]
    fn switching_types_off_stands_a_types_methods_directly_in_the_file() {
        let mut cut = opened(["a", "a/beside.rs"]);
        cut.set(switch(RUST, ResultKind::Types), Setting::Off);
        let view = boundary_view(&fixture_with_a_method(), &cut).unwrap();

        assert!(view.graph.element(&id("a/beside.rs#type:Config")).is_none());
        assert!(draws_edge(
            &view,
            &containment("a/beside.rs", "a/beside.rs#function:Config::load")
        ));
        assert_eq!(
            view.provenance[&dependency("a/beside.rs#function:Config::load", "b")],
            BTreeSet::from([dependency("a/beside.rs#function:Config::load", "b/lib.rs")]),
            "the method keeps its own arrow"
        );
    }

    #[test]
    fn switching_modules_off_pools_their_declarations_in_the_file() {
        let mut graph = fixture();
        for (module, item) in [
            ("a/beside.rs#module:one", "a/beside.rs#type:one::One"),
            ("a/beside.rs#module:two", "a/beside.rs#type:two::Two"),
        ] {
            add_declaration(
                &mut graph,
                "a/beside.rs",
                module,
                DeclarationKind::Module,
                Some(RUST),
            );
            add_declaration(&mut graph, module, item, DeclarationKind::Type, Some(RUST));
        }
        import(
            &mut graph,
            "a/beside.rs#type:one::One",
            "a/beside.rs#type:two::Two",
            RUST,
        );
        let mut cut = opened(["a", "a/beside.rs"]);
        cut.set(switch(RUST, ResultKind::Modules), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        for item in ["a/beside.rs#type:one::One", "a/beside.rs#type:two::Two"] {
            assert!(
                draws_edge(&view, &containment("a/beside.rs", item)),
                "{item} stands past its switched-off module in the file"
            );
        }
        assert!(
            draws_edge(
                &view,
                &dependency("a/beside.rs#type:one::One", "a/beside.rs#type:two::Two")
            ),
            "what passed between the two modules passes between their types"
        );
    }

    #[test]
    fn a_declaration_no_analyzer_read_draws_whatever_is_switched_off() {
        let mut graph = fixture_with_items();
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#function:planned",
            DeclarationKind::Function,
            None,
        );
        let view = boundary_view(&graph, &all_off(&graph, ["b", "b/lib.rs"])).unwrap();

        assert!(
            view.graph
                .element(&id("b/lib.rs#function:planned"))
                .is_some()
        );
    }

    #[test]
    fn directories_and_files_draw_with_every_switch_off() {
        let graph = fixture_with_items();
        let view = boundary_view(&graph, &all_off(&graph, ["a", "a/lib", "b"])).unwrap();

        assert_eq!(
            drawn(&view),
            ids([
                ".",
                "a",
                "a/lib",
                "a/lib/util.rs",
                "a/beside.rs",
                "b",
                "b/lib.rs",
                "b/beside.rs",
            ])
        );
    }

    #[test]
    fn a_dependency_with_one_of_two_origins_off_still_draws() {
        let mut graph = fixture();
        import(&mut graph, "a/lib/util.rs", "b/lib.rs", GO);
        let mut cut = Cut::whole();
        cut.set(switch(RUST, ResultKind::Imports), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        assert_eq!(
            view.provenance[&dependency("a", "b")],
            BTreeSet::from([dependency("a/lib/util.rs", "b/lib.rs")])
        );
    }

    #[test]
    fn a_dependency_with_every_origin_off_leaves_the_roll_up() {
        let mut cut = Cut::whole();
        cut.set(switch(RUST, ResultKind::Imports), Setting::Off);
        let view = boundary_view(&fixture(), &cut).unwrap();

        assert!(view.provenance.is_empty());
        assert!(
            view.graph
                .relations()
                .all(|relation| relation.kind != RelationKind::DependsOn)
        );
    }

    #[test]
    fn a_dependency_with_every_origin_off_is_not_reported_as_unscoped() {
        let mut cut = Cut::whole();
        cut.set(switch(GO, ResultKind::Types), Setting::Off);
        cut.set(switch(GO, ResultKind::Imports), Setting::Off);
        let view = boundary_view(&fixture_with_a_stray(), &cut).unwrap();

        assert!(view.unscoped.is_empty());
    }

    #[test]
    fn a_dependency_with_every_origin_off_makes_no_partner_stub() {
        let mut cut = scoped("a/lib/util.rs", []);
        cut.set(switch(GO, ResultKind::Imports), Setting::Off);
        let view = boundary_view(&neighbourhood(), &cut).unwrap();

        assert_eq!(view.stubs, ids(["a/other", "b"]));
        assert_eq!(drawn(&view), ids(["a/lib/util.rs", "a/other", "b"]));
    }

    #[test]
    fn a_dependency_without_origin_draws_whatever_is_switched_off() {
        let mut graph = fixture();
        graph
            .add_relation(dependency("a/beside.rs", "b/beside.rs"))
            .unwrap();
        let view = boundary_view(&graph, &all_off(&graph, [])).unwrap();

        assert_eq!(
            view.provenance,
            BTreeMap::from([(
                dependency("a", "b"),
                BTreeSet::from([dependency("a/beside.rs", "b/beside.rs")])
            )]),
            "the plan's dependency draws, and the switched-off import does not"
        );
    }

    #[test]
    fn a_switched_off_mark_leaves_the_views_element() {
        let mut graph = fixture();
        add_marked_directory(
            &mut graph,
            ".",
            "both",
            [mark(RUST, "both"), mark(GO, "both")],
        );
        let mut cut = Cut::whole();
        cut.set(switch(RUST, ResultKind::Marks), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        let both = view.graph.element(&id("both")).unwrap();
        assert_eq!(both.marks(), &BTreeSet::from([mark(GO, "both")]));
        assert_eq!(both.name(), &name_of("both"));
        assert!(view.graph.element(&id("a")).unwrap().marks().is_empty());
    }

    /// The fixture holding results of two analyzers: Rust marks, imports,
    /// declared dependencies and types, and Go functions, besides a
    /// declaration and a dependency a plan added.
    fn fixture_of_two_analyzers() -> ArchitectureGraph {
        let mut graph = fixture_with_a_manifest();
        add_declaration(
            &mut graph,
            "b/lib.rs",
            "b/lib.rs#type:Thing",
            DeclarationKind::Type,
            Some(RUST),
        );
        add_declaration(
            &mut graph,
            "a/beside.rs",
            "a/beside.rs#function:run",
            DeclarationKind::Function,
            Some(GO),
        );
        add_declaration(
            &mut graph,
            "b/beside.rs",
            "b/beside.rs#function:planned",
            DeclarationKind::Function,
            None,
        );
        graph
            .add_relation(dependency("a/beside.rs", "b/beside.rs"))
            .unwrap();
        graph
    }

    #[test]
    fn the_offered_switches_are_exactly_the_pairs_the_graph_holds() {
        let board = Switchboard::of(&fixture_of_two_analyzers());

        assert_eq!(
            board.switches(),
            &BTreeSet::from([
                switch(RUST, ResultKind::Marks),
                switch(RUST, ResultKind::DeclaredDependencies),
                switch(RUST, ResultKind::Imports),
                switch(RUST, ResultKind::Types),
                switch(GO, ResultKind::Functions),
            ])
        );
        assert_eq!(
            board.analyzers(),
            BTreeSet::from([&analyzer(GO), &analyzer(RUST)])
        );
    }

    #[test]
    fn a_result_stands_under_the_switch_of_its_analyzer_and_kind() {
        let graph = fixture_of_two_analyzers();
        let element = |text: &str| graph.element(&id(text)).unwrap();

        assert_eq!(
            Switch::of_element(element("a/beside.rs#function:run")),
            Some(switch(GO, ResultKind::Functions))
        );
        assert_eq!(
            Switch::of_element(element("b/beside.rs#function:planned")),
            None
        );
        assert_eq!(Switch::of_element(element("b")), None);
        assert_eq!(Switch::of_element(element("b/lib.rs")), None);
        assert_eq!(
            Switch::of_mark(&mark(GO, "c")),
            switch(GO, ResultKind::Marks)
        );
        assert_eq!(
            Switch::of_origin(&DependencyOrigin {
                analyzer: analyzer(RUST),
                kind: DependencyKind::Declared,
            }),
            switch(RUST, ResultKind::DeclaredDependencies)
        );
    }

    #[test]
    fn a_whole_analyzer_switches_in_one_act() {
        let board = Switchboard::of(&fixture_of_two_analyzers());
        let mut cut = Cut::whole();

        cut.set_analyzer(&board, &analyzer(RUST), Setting::Off);
        assert_eq!(
            cut.off,
            board
                .switches_of(&analyzer(RUST))
                .cloned()
                .collect::<BTreeSet<_>>()
        );
        assert!(cut.is_on(&switch(GO, ResultKind::Functions)));

        cut.set_analyzer(&board, &analyzer(RUST), Setting::On);
        assert!(cut.off.is_empty());
    }

    #[test]
    fn a_kind_switches_across_every_analyzer_in_one_act() {
        let mut graph = fixture();
        import(&mut graph, "a/lib/util.rs", "b/lib.rs", GO);
        let board = Switchboard::of(&graph);
        let mut cut = Cut::whole();

        cut.set_kind(&board, ResultKind::Imports, Setting::Off);
        assert_eq!(
            cut.off,
            BTreeSet::from([
                switch(RUST, ResultKind::Imports),
                switch(GO, ResultKind::Imports),
            ])
        );

        cut.set_kind(&board, ResultKind::Imports, Setting::On);
        assert!(cut.off.is_empty());
    }

    #[test]
    fn an_analyzer_is_wholly_off_only_when_it_offers_something_and_all_of_it_is_off() {
        let board = Switchboard::of(&fixture_of_two_analyzers());
        let mut cut = Cut::whole();

        cut.set(switch(RUST, ResultKind::Imports), Setting::Off);
        assert!(!cut.analyzer_is_off(&board, &analyzer(RUST)));

        cut.set_analyzer(&board, &analyzer(RUST), Setting::Off);
        assert!(cut.analyzer_is_off(&board, &analyzer(RUST)));
        assert!(!cut.analyzer_is_off(&board, &analyzer(GO)));

        cut.set(switch("Bazel", ResultKind::Marks), Setting::Off);
        assert!(
            !cut.analyzer_is_off(&board, &analyzer("Bazel")),
            "an analyzer that offers nothing is never off"
        );
    }

    #[test]
    fn a_box_holding_nothing_switched_on_cannot_open() {
        let graph = fixture_with_items();
        let mut cut = opened(["a", "a/lib"]);
        cut.set(switch(RUST, ResultKind::Functions), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        assert!(
            !view.openable.contains(&id("a/lib/util.rs")),
            "a/lib/util.rs holds one function, and functions are switched off"
        );
        assert!(!cut.expand(&view, &id("a/lib/util.rs")));

        cut.set(switch(RUST, ResultKind::Functions), Setting::On);
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.openable.contains(&id("a/lib/util.rs")));
    }

    #[test]
    fn a_box_showing_a_single_box_cannot_collapse_further() {
        let graph = fixture();
        let mut cut = Cut::whole();
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(!cut.collapse(&view, &id("a")));
        assert_eq!(cut, Cut::whole());
    }

    #[test]
    fn expand_fully_opens_a_whole_subtree() {
        let graph = fixture_with_items();
        let mut cut = Cut::whole();
        let view = boundary_view(&graph, &cut).unwrap();

        assert!(cut.expand_fully(&view, &graph, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        for inside in [
            "a/lib",
            "a/lib/util.rs",
            "a/lib/util.rs#function:go",
            "a/beside.rs#function:near",
        ] {
            assert!(
                view.graph.element(&id(inside)).is_some(),
                "{inside} stands open with everything above it"
            );
        }
        assert!(
            view.graph.element(&id("b/lib.rs")).is_none(),
            "the directory beside it stays whole"
        );
        assert!(
            !cut.expand_fully(&view, &graph, &id("a")),
            "a subtree already open opens no further"
        );
    }

    #[test]
    fn the_frontier_steps_one_layer_at_a_time() {
        let graph = fixture();
        let mut cut = Cut::whole();

        let view = boundary_view(&graph, &cut).unwrap();
        assert!(cut.expand_frontier(&view));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib")).is_some());
        assert!(
            view.graph.element(&id("a/lib/util.rs")).is_none(),
            "one step opens the first layer, not what its directories hold"
        );

        assert!(cut.expand_frontier(&view));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib/util.rs")).is_some());
        assert!(
            !cut.expand_frontier(&view),
            "a picture with nothing left to open steps nowhere"
        );

        assert!(cut.collapse_frontier(&view));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(
            view.graph.element(&id("a/lib/util.rs")).is_none(),
            "the innermost open box closed first"
        );
        assert!(view.graph.element(&id("a/lib")).is_some());
    }

    #[test]
    fn an_open_id_naming_no_element_changes_nothing() {
        let plain = boundary_view(&fixture(), &Cut::whole()).unwrap();
        let stale = boundary_view(&fixture(), &opened(["gone"])).unwrap();
        assert_eq!(plain, stale);
    }

    #[test]
    fn the_concrete_relations_behind_an_edge_are_its_provenance() {
        let view = boundary_view(&fixture(), &Cut::whole()).unwrap();
        assert_eq!(
            view.concrete_behind(&dependency("a", "b")),
            BTreeSet::from([dependency("a/lib/util.rs", "b/lib.rs")])
        );
    }

    #[test]
    fn an_edge_the_view_does_not_draw_answers_for_nothing() {
        let view = boundary_view(&fixture(), &Cut::whole()).unwrap();
        assert!(view.concrete_behind(&dependency("b", "a")).is_empty());
    }

    #[test]
    fn a_scoped_picture_holds_the_scope_the_partners_at_its_border_and_nothing_else() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", [])).unwrap();

        assert_eq!(drawn(&view), ids(["a/lib/util.rs", "a/other", "b", "c"]));
        assert_eq!(view.stubs, ids(["a/other", "b", "c"]));
    }

    #[test]
    fn a_scoped_box_stands_at_the_root_of_the_picture() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", [])).unwrap();

        assert!(
            view.graph
                .relations()
                .all(|r| r.kind != RelationKind::Contains || r.to != id("a/lib/util.rs")),
            "no frame is drawn around the box the picture is about"
        );
    }

    #[test]
    fn a_partner_stands_as_the_largest_box_that_leaves_the_scope_out() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", [])).unwrap();

        assert!(
            view.graph.element(&id("b/lib.rs#function:deep")).is_none(),
            "a partner elsewhere in the tree stands as the directory beside the scope's own"
        );
        assert!(
            view.graph.element(&id("a/other/deep.rs")).is_none(),
            "a partner in a directory the scope shares stands as the box beside the scope"
        );
        assert!(
            view.graph
                .relations()
                .all(|r| r.kind != RelationKind::Contains),
            "every partner is one closed box, so the picture nests nothing"
        );
    }

    #[test]
    fn every_dependency_to_one_partner_gathers_on_the_stub_that_stands_for_it() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", [])).unwrap();

        assert_eq!(
            view.provenance[&dependency("a/lib/util.rs", "b")],
            BTreeSet::from([
                dependency("a/lib/util.rs", "b/lib.rs#function:deep"),
                dependency("a/lib/util.rs", "b/lib.rs"),
            ])
        );
        assert_eq!(
            view.provenance[&dependency("c", "a/lib/util.rs")],
            BTreeSet::from([dependency("c/lib.go", "a/lib/util.rs")]),
            "a dependency reaching into the scope stands as readily as one leaving it"
        );
    }

    #[test]
    fn a_dependency_between_two_partners_leaves_a_scoped_picture() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", [])).unwrap();

        assert!(!view.provenance.contains_key(&dependency("b", "c")));
        assert!(
            view.unscoped.is_empty(),
            "a dependency the picture is not about is dropped, not reported"
        );
    }

    #[test]
    fn a_partner_stays_closed_however_the_reader_asks_to_open_it() {
        let graph = neighbourhood();
        let mut cut = scoped("a/lib/util.rs", []);
        let view = boundary_view(&graph, &cut).unwrap();

        assert!(!cut.expand(&view, &id("b")));
        assert!(!cut.collapse(&view, &id("b")));
        assert!(!cut.expand_fully(&view, &graph, &id("b")));
        assert_eq!(cut, scoped("a/lib/util.rs", []));
    }

    #[test]
    fn an_open_flag_on_a_partner_is_ignored_while_the_scope_stands() {
        let view = boundary_view(&neighbourhood(), &scoped("a/lib/util.rs", ["b"])).unwrap();

        assert!(view.graph.element(&id("b/lib.rs")).is_none());
        assert!(
            !view.open.contains(&id("b")) && !view.openable.contains(&id("b")),
            "a stub stands whole, and offers nothing to open"
        );
    }

    #[test]
    fn a_partner_draws_with_its_switch_off() {
        let mut graph = fixture_with_items();
        add_declaration(
            &mut graph,
            "a/lib/util.rs",
            "a/lib/util.rs#type:Helper",
            DeclarationKind::Type,
            Some(RUST),
        );
        import(
            &mut graph,
            "a/lib/util.rs#function:go",
            "a/lib/util.rs#type:Helper",
            RUST,
        );
        let mut cut = scoped("a/lib/util.rs#function:go", []);
        cut.set(switch(RUST, ResultKind::Types), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        assert_eq!(view.stubs, ids(["a/lib/util.rs#type:Helper"]));
        assert_eq!(
            drawn(&view),
            ids(["a/lib/util.rs#function:go", "a/lib/util.rs#type:Helper"])
        );
    }

    #[test]
    fn a_scoped_declaration_draws_with_its_switch_off() {
        let mut cut = scoped("a/lib/util.rs#function:go", []);
        cut.set(switch(RUST, ResultKind::Functions), Setting::Off);
        let view = boundary_view(&fixture_with_items(), &cut).unwrap();

        assert_eq!(drawn(&view), ids(["a/lib/util.rs#function:go"]));
    }

    #[test]
    fn a_box_inside_the_scope_opens_as_it_would_without_a_scope() {
        let graph = neighbourhood();
        let mut cut = scoped("a", []);

        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(drawn(&view), ids(["a", "b", "c"]));

        assert!(cut.expand(&view, &id("a")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(view.graph.element(&id("a/lib")).is_some());
        assert!(view.graph.element(&id("a/other")).is_some());
    }

    #[test]
    fn the_scoped_frames_own_code_answers_from_the_frame_itself() {
        let mut graph = neighbourhood();
        add_declaration(
            &mut graph,
            "a/lib/util.rs",
            "a/lib/util.rs#function:go",
            DeclarationKind::Function,
            Some(RUST),
        );
        let view = boundary_view(&graph, &scoped("a", ["a", "a/lib", "a/lib/util.rs"])).unwrap();

        assert_eq!(
            view.provenance[&dependency("a/lib/util.rs", "b")],
            BTreeSet::from([
                dependency("a/lib/util.rs", "b/lib.rs"),
                dependency("a/lib/util.rs", "b/lib.rs#function:deep"),
            ])
        );
    }

    #[test]
    fn a_partner_naming_the_scoped_frame_as_a_whole_stands_at_its_border() {
        let mut graph = neighbourhood();
        import(&mut graph, "c/lib.go", "a", GO);
        let view = boundary_view(&graph, &scoped("a", ["a", "a/lib"])).unwrap();

        assert!(view.graph.element(&id("c")).is_some());
        assert_eq!(
            view.provenance[&dependency("c", "a")],
            BTreeSet::from([dependency("c/lib.go", "a")]),
            "a dependency naming the scoped frame as a whole attaches to the \
             frame's border, exactly as it does without a scope"
        );
    }

    #[test]
    fn a_scope_on_a_single_declaration_shows_it_among_its_partners() {
        let mut graph = neighbourhood();
        add_declaration(
            &mut graph,
            "a/lib/util.rs",
            "a/lib/util.rs#function:go",
            DeclarationKind::Function,
            Some(RUST),
        );
        import(
            &mut graph,
            "a/lib/util.rs#function:go",
            "b/lib.rs#function:deep",
            RUST,
        );
        let view = boundary_view(&graph, &scoped("a/lib/util.rs#function:go", [])).unwrap();

        assert_eq!(drawn(&view), ids(["a/lib/util.rs#function:go", "b"]));
        assert_eq!(
            view.provenance[&dependency("a/lib/util.rs#function:go", "b")],
            BTreeSet::from([dependency(
                "a/lib/util.rs#function:go",
                "b/lib.rs#function:deep"
            )])
        );
    }

    #[test]
    fn a_scope_naming_no_element_leaves_the_whole_picture_standing() {
        let plain = boundary_view(&fixture(), &Cut::whole()).unwrap();
        let stale = boundary_view(&fixture(), &scoped("gone", [])).unwrap();
        assert_eq!(plain, stale);
    }

    /// A graph holding only the root directory.
    fn bare_root() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                ElementId::root(),
                name_of("."),
                BTreeSet::new(),
            ))
            .unwrap();
        graph
    }

    /// . ⊃ {crates ⊃ crates/app ⊃ {crates/app/main.rs, crates/app/lib.rs},
    ///      docs ⊃ docs/guide.md}
    ///
    /// crates carries a Rust mark and crates/app a Go mark, so the two
    /// switch apart.
    fn chained() -> ArchitectureGraph {
        let mut graph = bare_root();
        add_marked_directory(&mut graph, ".", "crates", [mark(RUST, "workspace")]);
        add_marked_directory(&mut graph, "crates", "crates/app", [mark(GO, "app")]);
        add_file(&mut graph, "crates/app", "crates/app/main.rs");
        add_file(&mut graph, "crates/app", "crates/app/lib.rs");
        add_directory(&mut graph, ".", "docs");
        add_file(&mut graph, "docs", "docs/guide.md");
        graph
    }

    /// `chained` with a chain of three beside it:
    /// src ⊃ src/a ⊃ src/a/b ⊃ {src/a/b/one.rs, src/a/b/two.rs}.
    fn chained_three_deep() -> ArchitectureGraph {
        let mut graph = chained();
        add_directory(&mut graph, ".", "src");
        add_directory(&mut graph, "src", "src/a");
        add_directory(&mut graph, "src/a", "src/a/b");
        add_file(&mut graph, "src/a/b", "src/a/b/one.rs");
        add_file(&mut graph, "src/a/b", "src/a/b/two.rs");
        graph
    }

    fn drawn_name(view: &BoundaryView, text: &str) -> String {
        view.graph
            .element(&id(text))
            .unwrap()
            .name()
            .as_str()
            .to_owned()
    }

    #[test]
    fn a_directory_holding_only_one_directory_folds_with_it_into_one_box_named_by_both() {
        let view = boundary_view(&chained(), &Cut::whole()).unwrap();

        assert_eq!(drawn(&view), ids([".", "crates/app", "docs"]));
        assert_eq!(drawn_name(&view, "crates/app"), "crates/app");
        assert!(draws_edge(&view, &containment(".", "crates/app")));
    }

    #[test]
    fn a_chain_of_three_directories_folds_into_one_box() {
        let view = boundary_view(&chained_three_deep(), &Cut::whole()).unwrap();

        assert_eq!(drawn(&view), ids([".", "crates/app", "docs", "src/a/b"]));
        assert_eq!(drawn_name(&view, "src/a/b"), "src/a/b");
    }

    #[test]
    fn a_directory_holding_a_single_file_does_not_fold() {
        let view = boundary_view(&chained(), &opened(["docs"])).unwrap();

        assert_eq!(drawn_name(&view, "docs"), "docs");
        assert!(draws_edge(&view, &containment("docs", "docs/guide.md")));
        assert!(!view.folded.contains_key(&id("docs")));
    }

    #[test]
    fn the_root_does_not_fold_into_its_only_child_while_the_chain_below_it_does() {
        let mut graph = bare_root();
        add_directory(&mut graph, ".", "outer");
        add_directory(&mut graph, "outer", "outer/inner");
        add_file(&mut graph, "outer/inner", "outer/inner/one.rs");
        add_file(&mut graph, "outer/inner", "outer/inner/two.rs");
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert_eq!(drawn(&view), ids([".", "outer/inner"]));
        assert_eq!(drawn_name(&view, "."), ".");
        assert_eq!(drawn_name(&view, "outer/inner"), "outer/inner");
        assert_eq!(
            view.folded,
            BTreeMap::from([(id("outer"), id("outer/inner"))])
        );
    }

    #[test]
    fn a_root_holding_only_one_directory_draws_around_it() {
        let mut graph = bare_root();
        add_directory(&mut graph, ".", "src");
        add_file(&mut graph, "src", "src/main.rs");
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert_eq!(drawn(&view), ids([".", "src"]));
        assert!(draws_edge(&view, &containment(".", "src")));
        assert!(view.folded.is_empty());
    }

    #[test]
    fn a_dependency_ending_at_an_upper_directory_of_a_chain_attaches_to_its_box() {
        let mut graph = chained();
        import(&mut graph, "docs/guide.md", "crates", RUST);
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert_eq!(
            view.provenance,
            BTreeMap::from([(
                dependency("docs", "crates/app"),
                BTreeSet::from([dependency("docs/guide.md", "crates")])
            )])
        );
    }

    #[test]
    fn a_folded_box_shows_the_marks_of_every_directory_of_its_chain_that_are_switched_on() {
        let graph = chained();
        let view = boundary_view(&graph, &Cut::whole()).unwrap();
        assert_eq!(
            view.graph.element(&id("crates/app")).unwrap().marks(),
            &BTreeSet::from([mark(RUST, "workspace"), mark(GO, "app")])
        );

        let mut cut = Cut::whole();
        cut.set(switch(RUST, ResultKind::Marks), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();
        assert_eq!(
            view.graph.element(&id("crates/app")).unwrap().marks(),
            &BTreeSet::from([mark(GO, "app")])
        );
    }

    #[test]
    fn neither_a_switch_nor_the_frontier_renames_a_folded_box() {
        let graph = chained();
        let closed = boundary_view(&graph, &Cut::whole()).unwrap();
        let open = boundary_view(&graph, &opened(["crates/app"])).unwrap();
        let off = boundary_view(&graph, &all_off(&graph, [])).unwrap();

        for view in [&closed, &open, &off] {
            assert_eq!(drawn_name(view, "crates/app"), "crates/app");
        }
    }

    #[test]
    fn a_sibling_in_the_graph_unfolds_the_chain() {
        let mut graph = chained();
        add_file(&mut graph, "crates", "crates/README.md");
        let view = boundary_view(&graph, &opened(["crates"])).unwrap();

        assert_eq!(
            drawn(&view),
            ids([".", "crates", "crates/app", "crates/README.md", "docs"])
        );
        assert_eq!(drawn_name(&view, "crates"), "crates");
        assert_eq!(drawn_name(&view, "crates/app"), "app");
        assert!(view.folded.is_empty());
    }

    #[test]
    fn opening_a_folded_box_shows_the_contents_of_its_deepest_directory() {
        let graph = chained();
        let mut cut = Cut::whole();
        let view = boundary_view(&graph, &cut).unwrap();

        assert!(cut.expand(&view, &id("crates/app")));
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(draws_edge(
            &view,
            &containment("crates/app", "crates/app/main.rs")
        ));
        assert!(draws_edge(
            &view,
            &containment("crates/app", "crates/app/lib.rs")
        ));
    }

    #[test]
    fn an_open_flag_on_a_folded_away_directory_opens_nothing() {
        let graph = chained();
        assert_eq!(
            boundary_view(&graph, &opened(["crates"])).unwrap(),
            boundary_view(&graph, &Cut::whole()).unwrap()
        );
    }

    #[test]
    fn folded_maps_every_folded_away_directory_to_its_box_whether_drawn_or_not() {
        let cut = Cut {
            open: BTreeSet::new(),
            ..Cut::whole()
        };
        let view = boundary_view(&chained_three_deep(), &cut).unwrap();

        assert_eq!(drawn(&view), ids(["."]));
        assert_eq!(
            view.folded,
            BTreeMap::from([
                (id("crates"), id("crates/app")),
                (id("src"), id("src/a/b")),
                (id("src/a"), id("src/a/b")),
            ])
        );
    }

    #[test]
    fn a_scope_on_a_folded_away_directory_is_a_scope_on_its_box() {
        let mut graph = chained();
        import(&mut graph, "docs/guide.md", "crates", RUST);
        let upper = boundary_view(&graph, &scoped("crates", [])).unwrap();
        let deepest = boundary_view(&graph, &scoped("crates/app", [])).unwrap();

        assert_eq!(upper, deepest);
        assert_eq!(drawn(&upper), ids(["crates/app", "docs"]));
        assert_eq!(
            upper.provenance[&dependency("docs", "crates/app")],
            BTreeSet::from([dependency("docs/guide.md", "crates")]),
            "a dependency naming the upper directory reaches the scoped box"
        );
    }

    #[test]
    fn a_partner_behind_a_folded_chain_stands_as_its_box() {
        let mut graph = chained();
        import(&mut graph, "docs/guide.md", "crates/app/main.rs", RUST);
        import(&mut graph, "docs/guide.md", "crates", RUST);
        let view = boundary_view(&graph, &scoped("docs", [])).unwrap();

        assert_eq!(view.stubs, ids(["crates/app"]));
        assert_eq!(
            view.provenance[&dependency("docs", "crates/app")],
            BTreeSet::from([
                dependency("docs/guide.md", "crates/app/main.rs"),
                dependency("docs/guide.md", "crates"),
            ])
        );
    }

    /// . ⊃ {go.mod, lib.go,
    ///      cmd ⊃ {cmd/other.go,
    ///             cmd/tool ⊃ {cmd/tool/main.go, cmd/tool/flags.go}}}
    fn nested_packages() -> ArchitectureGraph {
        let mut graph = bare_root();
        add_file(&mut graph, ".", "go.mod");
        add_file(&mut graph, ".", "lib.go");
        add_directory(&mut graph, ".", "cmd");
        add_file(&mut graph, "cmd", "cmd/other.go");
        add_directory(&mut graph, "cmd", "cmd/tool");
        add_file(&mut graph, "cmd/tool", "cmd/tool/main.go");
        add_file(&mut graph, "cmd/tool", "cmd/tool/flags.go");
        graph
    }

    #[test]
    fn a_dependency_on_the_directory_around_its_start_draws_from_the_inner_box_to_the_frame() {
        let mut graph = nested_packages();
        import(&mut graph, "cmd/tool/main.go", ".", GO);
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert_eq!(
            view.provenance,
            BTreeMap::from([(
                dependency("cmd", "."),
                BTreeSet::from([dependency("cmd/tool/main.go", ".")])
            )])
        );
    }

    #[test]
    fn an_arrow_to_the_frame_answers_for_the_dependencies_on_the_frame_itself() {
        let mut graph = nested_packages();
        import(&mut graph, "cmd/tool/main.go", "cmd", GO);
        declare(&mut graph, "cmd/tool/flags.go", "cmd", GO);
        let view = boundary_view(&graph, &opened(["cmd"])).unwrap();

        assert_eq!(
            view.concrete_behind(&dependency("cmd/tool", "cmd")),
            BTreeSet::from([
                dependency("cmd/tool/main.go", "cmd"),
                dependency("cmd/tool/flags.go", "cmd"),
            ])
        );
    }

    #[test]
    fn a_dependency_on_the_directory_around_its_start_draws_nothing_while_that_directory_is_closed()
    {
        let mut graph = nested_packages();
        import(&mut graph, "cmd/tool/main.go", "cmd", GO);
        let view = boundary_view(&graph, &Cut::whole()).unwrap();

        assert!(view.provenance.is_empty());
        assert!(view.unscoped.is_empty());
    }

    #[test]
    fn a_dependency_from_a_frame_onto_its_own_contents_stays_inside_it() {
        let mut graph = nested_packages();
        graph
            .add_relation(dependency("cmd", "cmd/tool/main.go"))
            .unwrap();
        let view = boundary_view(&graph, &opened(["cmd"])).unwrap();

        assert!(view.provenance.is_empty());
    }

    #[test]
    fn a_dependency_that_merely_resolves_to_the_frame_around_its_start_stays_inside_it() {
        let mut graph = nested_packages();
        add_declaration(
            &mut graph,
            "cmd",
            "cmd#type:Loose",
            DeclarationKind::Type,
            Some(GO),
        );
        import(&mut graph, "cmd/tool/main.go", "cmd#type:Loose", GO);
        let mut cut = opened(["cmd"]);
        cut.set(switch(GO, ResultKind::Types), Setting::Off);
        let view = boundary_view(&graph, &cut).unwrap();

        assert!(
            view.provenance.is_empty(),
            "the switched-off type stands in the frame, but the dependency \
             names the type, not the frame"
        );
    }

    #[test]
    fn a_dependency_on_a_file_holding_its_start_stays_inside_it() {
        let mut graph = nested_packages();
        add_declaration(
            &mut graph,
            "cmd/tool/main.go",
            "cmd/tool/main.go#function:main",
            DeclarationKind::Function,
            Some(GO),
        );
        import(
            &mut graph,
            "cmd/tool/main.go#function:main",
            "cmd/tool/main.go",
            GO,
        );
        let view = boundary_view(&graph, &opened(["cmd", "cmd/tool", "cmd/tool/main.go"])).unwrap();

        assert!(view.provenance.is_empty());
    }

    #[test]
    fn a_dependency_on_a_directory_folded_into_the_frame_draws_to_the_frame() {
        let mut graph = bare_root();
        add_directory(&mut graph, ".", "svc");
        add_directory(&mut graph, "svc", "svc/api");
        add_file(&mut graph, "svc/api", "svc/api/handler.go");
        add_directory(&mut graph, "svc/api", "svc/api/routes");
        add_file(&mut graph, "svc/api/routes", "svc/api/routes/one.go");
        add_file(&mut graph, "svc/api/routes", "svc/api/routes/two.go");
        import(&mut graph, "svc/api/routes/one.go", "svc", GO);
        let view = boundary_view(&graph, &opened(["svc/api"])).unwrap();

        assert_eq!(
            view.provenance,
            BTreeMap::from([(
                dependency("svc/api/routes", "svc/api"),
                BTreeSet::from([dependency("svc/api/routes/one.go", "svc")])
            )])
        );
    }

    #[test]
    fn a_scope_on_the_directory_around_a_start_draws_the_arrow_to_the_root_frame() {
        let mut graph = nested_packages();
        import(&mut graph, "cmd/tool/main.go", "cmd", GO);
        let view = boundary_view(&graph, &scoped("cmd", ["cmd"])).unwrap();

        assert_eq!(
            view.provenance,
            BTreeMap::from([(
                dependency("cmd/tool", "cmd"),
                BTreeSet::from([dependency("cmd/tool/main.go", "cmd")])
            )])
        );
    }

    #[test]
    fn a_scope_inside_the_directory_a_start_depends_on_leaves_the_dependency_unscoped() {
        let mut graph = nested_packages();
        import(&mut graph, "cmd/tool/main.go", "cmd", GO);
        let view = boundary_view(&graph, &scoped("cmd/tool", ["cmd/tool"])).unwrap();

        assert!(view.provenance.is_empty());
        assert!(view.stubs.is_empty());
        assert_eq!(
            view.unscoped,
            BTreeSet::from([dependency("cmd/tool/main.go", "cmd")]),
            "the directory holds the scope, so no stub can stand for it"
        );
    }
}
