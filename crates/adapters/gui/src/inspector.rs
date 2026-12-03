//! The inspector panel: what the selection is, and where to go from it.
//!
//! Every list the panel shows is also a way to travel. A row names a
//! boundary or a connection and selects it, so reading the architecture and
//! moving through it are one act. A row selects through `Session::select`
//! and `Session::reveal`, exactly as a click on the canvas does, so the note
//! editor and the picture follow a row as they follow a click.
//!
//! The rows themselves come from pure functions over the boundary view and
//! the full graph. The panel only paints what they answer.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{
    ArchitectureGraph, DependencyKind, DependencyOrigin, Element, ElementId, ElementKind,
    ElementName, Relation,
};
use cutaway_lenses::{BoundaryView, Cut, Switch};
use cutaway_planning::{ModificationKind, Plan, PlannedKind, ProposedChange};
use eframe::egui;

use crate::canvas::{self, EdgeStatus};
use crate::focus::subtree;
use crate::glyph;
use crate::label::{self, Labels, Renames, kind_name, kind_symbol};
use crate::{
    Modifying, Scene, Selection, Session, Standing, qualified, standing_of, status_of_group,
};

/// How many rows one list shows before it names the rest. The cap is a
/// display limit and not a data limit: the count above every list still
/// speaks for all of it, and the canvas draws all of it.
///
/// It is the rule for every list standing in a panel beside the picture, so
/// the lists of the comparison's panel and the declaration of a partial read
/// keep to it too.
pub(crate) const ROW_LIMIT: usize = 15;

pub(crate) fn show(ui: &mut egui::Ui, session: &mut Session) {
    // A picture the analyzers could not read the whole of says so above
    // everything else and goes on saying it, whatever the reader selects and
    // however far they scroll: the declaration is the only thing standing
    // between a thin picture and a reader taking it for a whole one.
    let declaration = session.declaration();
    if let Some(declaration) = &declaration {
        ui.colored_label(ui.visuals().warn_fg_color, declaration.warning.as_str());
        // The warning stands still while everything below it scrolls, and a
        // scrolling line meeting a standing one flush reads as a fault in
        // the painting: the rule between them says the panel is in two
        // parts on purpose.
        ui.separator();
    }
    let told = session.told();
    egui::ScrollArea::vertical().show(ui, |ui| {
        match &*told {
            Panel::Whole(whole) => nothing_selected(ui, session, whole.as_ref()),
            Panel::Node(panel) => node(ui, session, panel),
            Panel::Edge(panel) => edge(ui, session, panel),
            Panel::Gone => {}
        }
        // The files themselves come last. The panel's first job is what the
        // reader selected, and the line above the scroll already carries the
        // warning; down here the list only answers which files to go and
        // look at.
        if let Some(declaration) = &declaration {
            crate::partial_read_files(ui, "Where the reading stopped short:", declaration);
        }
    });
}

/// What the panel says, worked out once per selection and scene: every
/// list it shows and every standing it reads out. A frame only paints it.
pub(crate) enum Panel {
    /// Nothing is selected: the picture as a whole, where one stands.
    Whole(Option<Whole>),
    Node(NodePanel),
    Edge(EdgePanel),
    /// The selection names nothing the picture draws.
    Gone,
}

impl Panel {
    pub(crate) fn of(
        selection: Option<&Selection>,
        scene: &Result<Scene, String>,
        viewed: &ArchitectureGraph,
        renames: &Renames,
        plan: &Plan,
        cut: &Cut,
    ) -> Self {
        let Some(selection) = selection else {
            return Self::Whole(
                scene
                    .as_ref()
                    .ok()
                    .map(|scene| Whole::of(&scene.view, viewed)),
            );
        };
        let Ok(scene) = scene else {
            return Self::Gone;
        };
        match selection {
            Selection::Node(id) => {
                node_panel(scene, viewed, renames, plan, id).map_or(Self::Gone, Self::Node)
            }
            Selection::Edge(relation) => Self::Edge(edge_panel(scene, viewed, plan, cut, relation)),
        }
    }
}

/// What the panel says about the picture as a whole.
pub(crate) struct Whole {
    boundaries: usize,
    connections: usize,
    /// The dependencies with an endpoint no boundary holds.
    unscoped: Vec<Row>,
}

impl Whole {
    fn of(view: &BoundaryView, viewed: &ArchitectureGraph) -> Self {
        Self {
            boundaries: view.graph.elements().count(),
            connections: view.provenance.len(),
            unscoped: unscoped_rows(view, &Labels::of(viewed)),
        }
    }
}

/// One row of a list: what it says, and what clicking it selects.
#[derive(Debug)]
pub(crate) struct Row {
    /// The glyph the row opens with. None where the row opens with nothing
    /// but its text.
    glyph: Option<&'static str>,
    /// The ink the whole row speaks in, glyph and text alike, where the row
    /// answers a question the picture paints the answer of. A row is one
    /// answer, so it wears one colour and wears it whole; None leaves the
    /// colour to the theme.
    pub(crate) ink: Option<egui::Color32>,
    text: String,
    /// None when the row names something this view holds no boundary for.
    /// The row still reads; it just leads nowhere.
    pub(crate) target: Option<Selection>,
}

impl Row {
    /// The whole row as one run of text, glyph included.
    pub(crate) fn reading(&self) -> String {
        match self.glyph {
            Some(glyph) => format!("{glyph} {}", self.text),
            None => self.text.clone(),
        }
    }
}

/// How loudly a list speaks.
///
/// A list that answers what the reader selected carries the panel and reads
/// as the way onward it is. A list that stands there whatever the reader
/// does, such as what falls outside every boundary, is background: dozens
/// of loud rows drown the panel they only annotate. Both stay clickable;
/// only their voice differs.
#[derive(Clone, Copy)]
enum Prominence {
    Primary,
    Quiet,
}

fn nothing_selected(ui: &mut egui::Ui, session: &mut Session, whole: Option<&Whole>) {
    ui.heading("Boundaries");
    let mut chosen = None;
    if let Some(whole) = whole {
        ui.label(format!(
            "{} boundaries, {} connections.",
            whole.boundaries, whole.connections
        ));
        if !whole.unscoped.is_empty() {
            ui.separator();
            ui.label("Outside every boundary:");
            ui.small(format!(
                "{} dependencies fall outside every boundary.",
                whole.unscoped.len()
            ));
            chosen = list(ui, &whole.unscoped, Prominence::Quiet).or(chosen);
        }
    }
    if let Some(target) = chosen {
        go_to(session, &target);
    }
    ui.separator();
    help(ui);
}

fn help(ui: &mut egui::Ui) {
    ui.label(
        "Select a node or a connection to annotate it. Selecting a boundary keeps \
         everything inside it, and every dependency that crosses its border, at full \
         strength.",
    );
    ui.label(
        "The connections the selection depends on turn cyan, and the ones that depend \
         on it turn magenta; the panel lists them the same way. Both paint over the \
         picture while the selection stands.",
    );
    ui.label("A box grows with the number of concepts inside it.");
    ui.label(
        "A connection that ends at a boundary's border speaks about the boundary's own \
         code or the boundary as a whole; the connections into its parts end at the \
         parts. A dependency can end at a directory that holds its start, as a file \
         importing the package it sits inside does: while that directory is open, the \
         connection runs from the inner box to the frame around it. What otherwise \
         passes between a boundary and its own contents stays inside it.",
    );
    ui.label(
        "Double-click a boundary to open one layer of its contents, or \
         shift+double-click it to open every layer beneath it; select it to \
         expand or collapse it from here.",
    );
    ui.label(
        "The switches under the toolbar show and hide what each analyzer read: its \
         marks, its inline modules, types and functions, its imports and its declared \
         dependencies. Click a switch, an analyzer to switch all it read, or a column \
         to switch that kind across every analyzer; the digit keys 1 to 6 switch the \
         columns, each digit the same kind in every project, and a column's tooltip \
         names its digit. Directories and files always stand. + and - open and close a \
         whole layer of boundaries. Whatever you selected carries over to the new \
         picture.",
    );
    ui.label(
        "A directory where a manifest declares a package names the kind of that \
         package in small type in its top right corner, in the colour of its \
         ecosystem; select the directory to read the package's name.",
    );
    ui.label(
        "A directory holding nothing but one directory folds into it as one box named \
         by both. Acting on that box acts on the deepest directory in it.",
    );
    ui.label(
        "Press F to focus the picture on the selected boundary; Escape shows \
         everything again.",
    );
    ui.label(
        "Press ctrl+F or / to search every element by its name, and every directory \
         by its marks, however the picture is cut; enter opens the picture down to \
         the one you choose and switches on what hides it.",
    );
    ui.label(
        "Severed connections turn red, drawn ones green; the plan saves to \
         cutaway.json in the repository. A connection with only part of its \
         concrete dependencies severed keeps its color and carries a red \
         mark by its arrowhead.",
    );
    ui.label(
        "A boundary planned for removal turns red with everything inside it, and \
         a boundary that exists only in the plan turns green. Select a boundary \
         to plan its removal, or to plan a directory or a file inside a directory \
         and a type or a function inside a file.",
    );
    ui.label(
        "A boundary that stays and changes turns amber: rename, split, merge or \
         rework it from its panel. A modification states intent for whoever \
         implements the plan and redraws nothing, so its note carries the rest \
         of the story.",
    );
    ui.label(
        "Scroll or pinch to zoom, drag to pan; shift+scroll pans too. Press Home, \
         click Fit, or double-click the background to bring the whole picture back.",
    );
}

fn node(ui: &mut egui::Ui, session: &mut Session, panel: &NodePanel) {
    let id = &panel.id;
    ui.heading(panel.heading.as_str());
    marks(ui, &panel.element);
    // The id is the element's path through the sources: a reader knows the
    // boundary by it even where two short names read alike.
    ui.small(egui::RichText::new(id.as_str()).monospace());
    plan_controls(ui, session, id, &panel.plan);
    modify_controls(ui, session, panel);
    opening_controls(ui, session, id, panel.deepens);
    note_editor(ui, session);
    add_controls(ui, session, id, panel.element.kind());
    let mut chosen = None;
    if !panel.contents.is_empty() {
        ui.separator();
        ui.label("Contains:");
        chosen = list(ui, &panel.contents, Prominence::Primary).or(chosen);
    }
    if panel.connections.is_empty() {
        ui.separator();
        ui.label("Nothing crosses this boundary.");
    }
    // The heading wears the ink of the rows under it, so the panel says
    // what the picture says: one colour per question the selection asks.
    for (heading, ink, rows) in [
        (
            "Depends on:",
            canvas::DEPENDENCY,
            &panel.connections.depends_on,
        ),
        ("Used by:", canvas::DEPENDENT, &panel.connections.used_by),
    ] {
        if rows.is_empty() {
            continue;
        }
        ui.separator();
        ui.colored_label(ink, heading);
        chosen = list(ui, rows, Prominence::Primary).or(chosen);
    }
    if let Some(target) = chosen {
        go_to(session, &target);
    }
}

fn edge(ui: &mut egui::Ui, session: &mut Session, panel: &EdgePanel) {
    let relation = &panel.relation;
    ui.heading(panel.heading.as_str());
    match panel.status {
        EdgeStatus::Existing => {
            ui.label("Existing dependency.");
            if ui.button("Sever").clicked() {
                session.sever(relation);
            }
        }
        EdgeStatus::Severed => {
            ui.colored_label(canvas::SEVERED, "Planned for removal.");
            if ui.button("Restore").clicked() {
                session.restore(relation);
            }
        }
        EdgeStatus::PartiallySevered { severed, total } => {
            ui.colored_label(
                canvas::SEVERED,
                format!("{severed} of {total} concrete dependencies severed."),
            );
            ui.horizontal(|ui| {
                if ui
                    .button("Sever")
                    .on_hover_text("Mark the remaining dependencies for removal too.")
                    .clicked()
                {
                    session.sever(relation);
                }
                if ui
                    .button("Restore")
                    .on_hover_text("Withdraw every planned removal behind this connection.")
                    .clicked()
                {
                    session.restore(relation);
                }
            });
        }
        EdgeStatus::Drawn => {
            ui.colored_label(canvas::DRAWN, "Planned addition.");
            if ui.button("Erase").clicked() {
                session.sever(relation);
            }
        }
    }
    note_editor(ui, session);
    if let Some(target) = concrete_dependencies(ui, &panel.provenance) {
        go_to(session, &target);
    }
}

/// Paints the concrete dependencies behind one connection under a line
/// that counts them, and answers with the selection a click on a row asked
/// for. A connection standing for nothing concrete lists nothing.
pub(crate) fn concrete_dependencies(ui: &mut egui::Ui, rows: &[Row]) -> Option<Selection> {
    if rows.is_empty() {
        return None;
    }
    ui.separator();
    ui.label(format!("Stands for {} concrete dependencies:", rows.len()));
    ui.small("Click a row to jump to its source.");
    list(ui, rows, Prominence::Primary)
}

/// What the plan does to this boundary, and the one act that changes it.
///
/// A removal takes everything inside the boundary with it, so an element
/// below one names the boundary that takes it and restores that boundary
/// instead of itself: the entry the plan carries sits at the root of the
/// subtree, and that is what a restore withdraws.
fn plan_controls(ui: &mut egui::Ui, session: &mut Session, id: &ElementId, plan: &PlanLine) {
    ui.separator();
    match plan {
        PlanLine::Existing => {
            if ui
                .button("Plan removal")
                .on_hover_text(
                    "Mark this boundary and everything inside it for removal, \
                     and sever every dependency that crosses its border.",
                )
                .clicked()
            {
                session.plan_removal(id);
            }
        }
        PlanLine::Removed { root, line } => {
            ui.colored_label(canvas::SEVERED, line.as_str());
            if ui.button("Restore").clicked() {
                session.restore_element(root);
            }
        }
        PlanLine::Added { erase } => {
            ui.colored_label(canvas::DRAWN, "Planned addition.");
            if ui.button(erase.as_str()).clicked() {
                session.erase_element(id);
            }
        }
    }
}

/// What the plan does to a box, as the panel reads it out.
enum PlanLine {
    /// The architecture holds it and the plan leaves it alone.
    Existing,
    /// Planned for removal by the entry on `root`: the box itself, or the
    /// boundary above it the line names.
    Removed { root: ElementId, line: String },
    /// The box exists only in the plan. Erasing it erases every planned
    /// element inside it too, and the button says how many beforehand.
    Added { erase: String },
}

impl PlanLine {
    fn of(
        scene: &Scene,
        viewed: &ArchitectureGraph,
        renames: &Renames,
        plan: &Plan,
        id: &ElementId,
    ) -> Self {
        match standing_of(plan, viewed, id) {
            Standing::Existing => Self::Existing,
            Standing::Removed { root } => {
                let line = if root == *id {
                    "Planned for removal.".to_owned()
                } else {
                    format!(
                        "Planned for removal: goes with {}.",
                        qualified(Some(scene), viewed, renames, &root)
                    )
                };
                Self::Removed { root, line }
            }
            Standing::Added => {
                let inside = plan
                    .planned_addition_of_element(id, viewed)
                    .iter()
                    .filter(|change| matches!(change, ProposedChange::AddElement(_)))
                    .count()
                    .saturating_sub(1);
                Self::Added {
                    erase: if inside == 0 {
                        "Erase".to_owned()
                    } else {
                        format!("Erase (takes {inside} inside)")
                    },
                }
            }
        }
    }
}

/// What the plan changes about a boundary that stays where it is, and the
/// acts that state it.
///
/// A modification is offered on an element the sources declare alone: an
/// element that exists only in the plan is edited as the addition it is, and
/// one on its way out is not renamed but removed. A modification already
/// planned reads back whatever the element's standing became, so a reader
/// who marks a modified boundary for removal still sees - and can withdraw -
/// what they stated before.
fn modify_controls(ui: &mut egui::Ui, session: &mut Session, panel: &NodePanel) {
    let id = &panel.id;
    if let Some(line) = &panel.modification {
        ui.separator();
        ui.colored_label(canvas::MODIFIED, line.as_str());
        if ui
            .button("Discard")
            .on_hover_text("Leave this element exactly as the sources have it.")
            .clicked()
        {
            session.discard_modification(id);
        }
        return;
    }
    if !matches!(panel.plan, PlanLine::Existing) {
        return;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Modify:");
        if ui
            .small_button("Rename")
            .on_hover_text("The element keeps everything but its name.")
            .clicked()
        {
            session.modifying = Modifying::Rename;
            session.modification_draft.clear();
        }
        if ui
            .small_button("Split")
            .on_hover_text("The element becomes several, named here.")
            .clicked()
        {
            session.modifying = Modifying::Split;
            session.modification_draft.clear();
        }
        if ui
            .small_button("Merge")
            .on_hover_text("The element folds into another; pick it on the canvas.")
            .clicked()
        {
            session.begin_merge(id);
        }
        if ui
            .small_button("Rework")
            .on_hover_text("The insides change and the picture does not. Say how in the note.")
            .clicked()
        {
            session.propose_modification(id, ModificationKind::Rework);
        }
    });
    match session.modifying {
        Modifying::Nothing => {}
        Modifying::Rename => modification_field(ui, session, id, "New name:", Session::plan_rename),
        Modifying::Split => modification_field(
            ui,
            session,
            id,
            "Becomes, comma separated:",
            Session::plan_split,
        ),
    }
}

/// What the plan states about one element that stays, in one line.
fn planned_modification(kind: &ModificationKind, labels: &Labels<'_>) -> String {
    match kind {
        ModificationKind::Rename { to } => format!("Planned rename to {to}."),
        ModificationKind::Split { into } => format!(
            "Planned split into {}.",
            into.names()
                .iter()
                .map(ElementName::as_str)
                .collect::<Vec<&str>>()
                .join(", ")
        ),
        ModificationKind::Merge { with } => {
            format!("Planned merge into {}.", labels.qualified(with))
        }
        ModificationKind::Rework => "Planned rework.".to_owned(),
    }
}

/// The field a modification takes its text from. The text goes through the
/// same act whether the reader finishes it with the key that finishes every
/// other field or with the button beside it.
fn modification_field(
    ui: &mut egui::Ui,
    session: &mut Session,
    id: &ElementId,
    prompt: &str,
    plan: fn(&mut Session, &ElementId),
) {
    ui.label(prompt);
    let mut asked = false;
    ui.horizontal(|ui| {
        let field = ui.text_edit_singleline(&mut session.modification_draft);
        asked = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        asked |= ui.button("Plan").clicked();
    });
    if asked {
        plan(session, id);
    }
}

/// One line per mark of a box: its label and the package it names, such as
/// "alpha package acme-engine", in the colour of the mark. A box without
/// marks says nothing here.
pub(crate) fn marks(ui: &mut egui::Ui, element: &Element) {
    for mark in element.marks() {
        ui.small(egui::RichText::new(label::mark_text(mark)).color(label::mark_ink(mark)));
    }
}

/// The kinds of element a reader may plan inside one of this kind: a
/// directory holds directories and files, a file holds types and functions,
/// and nothing is planned inside a declaration.
fn addable_kinds(parent: ElementKind) -> &'static [PlannedKind] {
    match parent {
        ElementKind::Directory => &[PlannedKind::Directory, PlannedKind::File],
        ElementKind::File => &[PlannedKind::Type, PlannedKind::Function],
        ElementKind::Module | ElementKind::Type | ElementKind::Function => &[],
    }
}

/// The field that plans a new element inside a box: its kind, its name, and
/// the act that puts it in the plan. A name or a parent the plan refuses
/// reads under the field, with the reason, until the reader asks again.
fn add_controls(ui: &mut egui::Ui, session: &mut Session, parent: &ElementId, kind: ElementKind) {
    let kinds = addable_kinds(kind);
    let Some(&first) = kinds.first() else {
        return;
    };
    if !kinds.contains(&session.addition.kind) {
        session.addition.kind = first;
    }
    ui.separator();
    ui.label("Add inside:");
    ui.horizontal(|ui| {
        for kind in kinds {
            if ui
                .selectable_label(
                    session.addition.kind == *kind,
                    kind_name(ElementKind::from(*kind)),
                )
                .clicked()
            {
                session.addition.kind = *kind;
            }
        }
    });
    let mut asked = false;
    ui.horizontal(|ui| {
        let field = ui.text_edit_singleline(&mut session.addition.name);
        // A name is finished by the key that finishes every other field, or
        // by the button beside it.
        asked = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        asked |= ui.button("Add").clicked();
    });
    if let Some(refused) = &session.addition.refused {
        ui.colored_label(ui.visuals().error_fg_color, refused);
    }
    if asked {
        session.add_element(parent, session.addition.kind);
    }
}

/// Opens or closes this one boundary while the rest of the picture stays
/// put, so the project stays whole while the boundary under study shows its
/// parts. Double-clicking the boundary opens it too, and shift held with the
/// double-click opens it fully.
///
/// Scoping the picture to the boundary stands beside them: it is the other
/// way of reading one boundary closely, and the only way of reading a
/// partner standing closed at the border of a scope.
///
/// `deepens` says whether opening the boundary and everything beneath it
/// would show more, which walks everything the boundary holds, so the panel
/// works it out once per selection and scene.
fn opening_controls(ui: &mut egui::Ui, session: &mut Session, id: &ElementId, deepens: bool) {
    let Ok(Scene { view, .. }) = &session.scene else {
        return;
    };
    if view.graph.element(id).is_none() {
        return;
    }
    let stub = view.stubs.contains(id);
    let open = view.open.contains(id);
    let openable = view.openable.contains(id);
    let line = if stub {
        "Stands whole at the border of the focus.".to_owned()
    } else {
        standing_line(open, openable)
    };
    ui.separator();
    ui.label(line);
    ui.horizontal(|ui| {
        let expand = ui.add_enabled(openable, egui::Button::new("Expand"));
        // A partner is closed because the picture is about the scope, not
        // because it holds nothing; the button says which of the two it is.
        let expand = if stub {
            expand.on_disabled_hover_text("Focus this boundary to look inside it.")
        } else {
            expand
        };
        if expand.clicked() {
            session.expand(id);
        }
        let deepen = ui.add_enabled(deepens, egui::Button::new("Open fully"));
        let deepen = if stub {
            deepen.on_disabled_hover_text("Focus this boundary to look inside it.")
        } else {
            deepen
                .on_hover_text("Open this boundary and everything beneath it (Shift+double-click).")
        };
        if deepen.clicked() {
            session.expand_fully(id);
        }
        if ui
            .add_enabled(open, egui::Button::new("Collapse"))
            .clicked()
        {
            session.collapse(id);
        }
        if ui
            .button("Focus (F)")
            .on_hover_text(
                "Show this boundary and its dependency partners alone. \
                 Esc shows everything again.",
            )
            .clicked()
        {
            session.focus(id);
        }
    });
}

/// Whether opening this boundary and everything beneath it would show
/// anything the picture does not show yet. A closed boundary deepens when it
/// can open at all; an open one deepens only while something drawn inside it
/// still stands closed over contents of its own.
fn can_deepen(view: &BoundaryView, id: &ElementId) -> bool {
    if view.openable.contains(id) {
        return true;
    }
    if !view.open.contains(id) {
        return false;
    }
    let inside = subtree(&view.graph, id);
    view.openable.iter().any(|deeper| inside.contains(deeper))
}

/// What a boundary shows of its contents, in one line. An open boundary
/// says it is open; a closed one that can open invites the reader; and one
/// whose opening would show nothing says that instead, because there is
/// nothing for Expand to reach.
fn standing_line(open: bool, openable: bool) -> String {
    if open {
        "Open.".to_owned()
    } else if openable {
        "Closed. Expand to open.".to_owned()
    } else {
        "Closed - nothing more to show.".to_owned()
    }
}

fn note_editor(ui: &mut egui::Ui, session: &mut Session) {
    ui.separator();
    ui.label("Note:");
    ui.text_edit_multiline(&mut session.note_draft);
    if ui.button("Save note").clicked() {
        session.save_note();
    }
}

/// Selects what a row names and brings it into view, exactly as a click on
/// the canvas would.
fn go_to(session: &mut Session, target: &Selection) {
    session.select(Some(target.clone()));
    session.reveal(target);
}

/// Paints one list of rows and answers with the selection a click asked
/// for. Rows past the cap collapse into a line that counts them.
fn list(ui: &mut egui::Ui, rows: &[Row], prominence: Prominence) -> Option<Selection> {
    let (shown, held_back) = capped(rows);
    let mut chosen = None;
    for row in shown {
        match &row.target {
            Some(target) => {
                if link(ui, row, prominence).clicked() {
                    chosen = Some(target.clone());
                }
            }
            None => {
                ui.small(row.reading());
            }
        }
    }
    if held_back > 0 {
        ui.small(format!("{} and {held_back} more", glyph::ELLIPSIS));
    }
    chosen
}

/// The rows a list shows, and how many the cap holds back.
fn capped<T>(rows: &[T]) -> (&[T], usize) {
    let shown = rows.len().min(ROW_LIMIT);
    (&rows[..shown], rows.len() - shown)
}

/// One clickable row. A boundary name can be long, and a wrapped row reads
/// as two entries, so the row truncates instead and shows its whole text
/// when the pointer rests on it.
///
/// A quiet row reads in the colour of an aside until the pointer reaches it,
/// and answers it with the link colour and an underline: the row must sit in
/// the background and still promise it leads somewhere.
///
/// A row that carries an ink of its own speaks in it whatever the pointer
/// does. The ink says which way a connection runs, and an answer that
/// changed colour under the pointer would say the connection had turned
/// around; the underline carries the promise instead.
fn link(ui: &mut egui::Ui, row: &Row, prominence: Prominence) -> egui::Response {
    let font = match prominence {
        Prominence::Primary => egui::TextStyle::Body,
        Prominence::Quiet => egui::TextStyle::Small,
    }
    .resolve(ui.style());
    let mut written = egui::text::LayoutJob::default();
    if let Some(glyph) = row.glyph {
        run(&mut written, glyph, &font, egui::Color32::PLACEHOLDER);
        run(&mut written, " ", &font, egui::Color32::PLACEHOLDER);
    }
    run(&mut written, &row.text, &font, egui::Color32::PLACEHOLDER);
    // The row decides its colour from its own hover, so it is laid out and
    // sensed first and painted after, rather than added as a whole.
    let (position, galley, response) = egui::Label::new(written)
        .truncate()
        .sense(egui::Sense::click())
        .layout_in_ui(ui);
    let linked = ui.visuals().hyperlink_color;
    let underlined = |color: egui::Color32| {
        egui::Stroke::new(ui.style().interact(&response).fg_stroke.width, color)
    };
    let (color, underline) = match (row.ink, prominence) {
        (Some(ink), _) if response.hovered() => (ink, underlined(ink)),
        (Some(ink), _) => (ink, egui::Stroke::NONE),
        (None, Prominence::Primary) => (linked, egui::Stroke::NONE),
        (None, Prominence::Quiet) if response.hovered() => (linked, underlined(linked)),
        (None, Prominence::Quiet) => (ui.visuals().weak_text_color(), egui::Stroke::NONE),
    };
    let elided = galley.elided;
    ui.painter()
        .add(egui::epaint::TextShape::new(position, galley, color).with_underline(underline));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if elided {
        response.on_hover_text(row.reading())
    } else {
        response
    }
}

/// Adds one run of a row's text. [`egui::Color32::PLACEHOLDER`] leaves the
/// colour to the paint, which is where a row learns whether the pointer
/// rests on it.
fn run(written: &mut egui::text::LayoutJob, text: &str, font: &egui::FontId, color: egui::Color32) {
    written.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        },
    );
}

/// What the panel says about a selected boundary.
pub(crate) struct NodePanel {
    id: ElementId,
    heading: String,
    /// The box as the view draws it: its kind decides what may be planned
    /// inside it, and its marks are the ones switched on.
    element: Element,
    plan: PlanLine,
    /// What the plan states about the box staying where it is, in one line;
    /// None where it states nothing.
    modification: Option<String>,
    /// Whether opening the box and everything beneath it would show more.
    deepens: bool,
    contents: Vec<Row>,
    connections: Connections,
}

fn node_panel(
    scene: &Scene,
    viewed: &ArchitectureGraph,
    renames: &Renames,
    plan: &Plan,
    id: &ElementId,
) -> Option<NodePanel> {
    let view = &scene.view;
    // The heading is where a reader reads what a boundary is called, so a
    // renamed one says what it becomes right there.
    let labels = Labels::renaming(&view.graph, renames);
    let element = view.graph.element(id)?;
    Some(NodePanel {
        id: id.clone(),
        heading: format!("{} {}", kind_symbol(element.kind()), labels.qualified(id)),
        element: element.clone(),
        plan: PlanLine::of(scene, viewed, renames, plan, id),
        modification: plan.modification_of(id).map(|modification| {
            planned_modification(&modification.kind, &Labels::renaming(viewed, renames))
        }),
        deepens: can_deepen(view, id),
        contents: contents_rows(&view.graph, &labels, id),
        connections: connection_rows(view, &labels, id),
    })
}

/// What the panel says about a selected connection.
pub(crate) struct EdgePanel {
    relation: Relation,
    heading: String,
    status: EdgeStatus,
    provenance: Vec<Row>,
}

fn edge_panel(
    scene: &Scene,
    viewed: &ArchitectureGraph,
    plan: &Plan,
    cut: &Cut,
    relation: &Relation,
) -> EdgePanel {
    let view = &scene.view;
    let labels = Labels::of(&view.graph);
    EdgePanel {
        relation: relation.clone(),
        heading: format!(
            "{} {} {}",
            labels.qualified(&relation.from),
            glyph::OUTWARD,
            labels.qualified(&relation.to)
        ),
        // How the plan stands toward the connection derives from the
        // concrete dependencies behind it rather than from its own name:
        // the name changes with every cut, the dependencies do not.
        status: status_of_group(plan, &view.concrete_behind(relation)),
        provenance: provenance_rows(
            view,
            viewed,
            &Labels::of(viewed),
            relation,
            cut,
            |dependency| planned(plan, dependency),
        ),
    }
}

/// What the plan does to one concrete dependency, as its row says it.
fn planned(plan: &Plan, dependency: &Relation) -> Fate {
    let word = if plan.plans_removal_of(dependency) {
        Some("severed")
    } else if plan.plans_addition_of(dependency) {
        Some("planned addition")
    } else {
        None
    };
    Fate { word, ink: None }
}

/// The boundaries a frame directly holds.
fn contents_rows(view: &ArchitectureGraph, labels: &Labels<'_>, id: &ElementId) -> Vec<Row> {
    view.contents_of(id)
        .map(|child| Row {
            glyph: None,
            ink: None,
            text: labels.label(child).text(),
            target: Some(Selection::Node(child.clone())),
        })
        .collect()
}

/// What a boundary connects to, one list per question the selection asks.
/// The reader asks what a boundary leans on and what leans on it as two
/// questions, and one list of rows makes them read the answers apart by
/// arrowhead; two lists answer them one each.
struct Connections {
    depends_on: Vec<Row>,
    used_by: Vec<Row>,
}

impl Connections {
    fn is_empty(&self) -> bool {
        self.depends_on.is_empty() && self.used_by.is_empty()
    }
}

/// What a boundary connects to: the drawn edges that touch it - the edges
/// on the frame's own border included - and the edges that cross the border
/// of anything it holds. Heaviest first within each list.
///
/// Each row wears the ink the canvas paints that connection in while the
/// boundary stands selected, so a row and the line it names are read as one
/// answer.
fn connection_rows(view: &BoundaryView, labels: &Labels<'_>, id: &ElementId) -> Connections {
    let crossing = crossings(view, &subtree(&view.graph, id));
    let names = labels.distinct(
        crossing
            .outward
            .iter()
            .chain(&crossing.inward)
            .map(|crossing| crossing.partner),
    );
    let rows = |crossings: &[Crossing<'_>], glyph, ink| {
        crossings
            .iter()
            .map(|crossing| Row {
                glyph: Some(glyph),
                ink: Some(ink),
                text: format!("{} ({})", names.name(crossing.partner), crossing.concrete),
                target: Some(Selection::Edge(crossing.edge.clone())),
            })
            .collect()
    };
    Connections {
        depends_on: rows(&crossing.outward, glyph::OUTWARD, canvas::DEPENDENCY),
        used_by: rows(&crossing.inward, glyph::INWARD, canvas::DEPENDENT),
    }
}

/// The dependencies with an endpoint no boundary holds. They lead nowhere:
/// the view has no boundary to select for them.
fn unscoped_rows(view: &BoundaryView, concrete: &Labels<'_>) -> Vec<Row> {
    let names = concrete.distinct(
        view.unscoped
            .iter()
            .flat_map(|relation| [&relation.from, &relation.to]),
    );
    view.unscoped
        .iter()
        .map(|relation| Row {
            glyph: None,
            ink: None,
            text: format!(
                "{} {} {}",
                names.name(&relation.from),
                glyph::OUTWARD,
                names.name(&relation.to)
            ),
            target: None,
        })
        .collect()
}

/// What happens to one concrete dependency in the picture its connection
/// stands in, as the dependency's row says it: a word ahead of the row's two
/// ends, and the ink the whole row speaks in. A dependency nothing happens
/// to says no word, and a row without an ink leaves its colour to the theme.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fate {
    pub(crate) word: Option<&'static str>,
    pub(crate) ink: Option<egui::Color32>,
}

/// The concrete dependencies behind one rolled-up edge, each leading to the
/// boundary its source shows up as at this detail. Each row opens with what
/// happens to its dependency, which is how a connection only part of which
/// goes lists which of its dependencies are going, and ends with the kind
/// its dependency was read as, so the arrow's detail tells apart what the
/// canvas draws alike.
///
/// A row names elements below the detail the view cuts at, so it reads them
/// through the labels of the full graph: only that graph holds them, and
/// only that graph holds the origins of each dependency.
pub(crate) fn provenance_rows(
    view: &BoundaryView,
    graph: &ArchitectureGraph,
    concrete: &Labels<'_>,
    relation: &Relation,
    cut: &Cut,
    fate: impl Fn(&Relation) -> Fate,
) -> Vec<Row> {
    let behind = || view.provenance.get(relation).into_iter().flatten();
    let names = concrete.distinct(behind().flat_map(|edge| [&edge.from, &edge.to]));
    behind()
        .map(|edge| {
            let Fate { word, ink } = fate(edge);
            Row {
                glyph: None,
                ink,
                text: format!(
                    "{}{} {} {}{}",
                    word.map(|word| format!("({word}) ")).unwrap_or_default(),
                    names.name(&edge.from),
                    glyph::OUTWARD,
                    names.name(&edge.to),
                    Witness::of(graph.origins(edge), cut)
                        .map(|witness| format!(" ({})", witness.text()))
                        .unwrap_or_default()
                ),
                target: view.box_showing(graph, &edge.from).map(Selection::Node),
            }
        })
        .collect()
}

/// The kind one dependency was read as, counting only the readings whose
/// switch is on: an import, a declared dependency, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Witness {
    Import,
    Declared,
    ImportAndDeclared,
}

impl Witness {
    /// None for a dependency no analyzer witnessed, such as one a plan
    /// draws, and for one analyzers read only through switches that are
    /// off: either way there is no kind of it to tell.
    fn of(origins: &BTreeSet<DependencyOrigin>, cut: &Cut) -> Option<Self> {
        let read_as = |kind: DependencyKind| {
            origins
                .iter()
                .any(|origin| origin.kind == kind && cut.is_on(&Switch::of_origin(origin)))
        };
        match (
            read_as(DependencyKind::Import),
            read_as(DependencyKind::Declared),
        ) {
            (true, true) => Some(Self::ImportAndDeclared),
            (true, false) => Some(Self::Import),
            (false, true) => Some(Self::Declared),
            (false, false) => None,
        }
    }

    /// The kind as a row of the arrow's detail names it.
    fn text(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Declared => "declared",
            Self::ImportAndDeclared => "import, declared",
        }
    }
}

/// The dependencies that cross one boundary's border, gathered by the
/// partner on the far side, heaviest first.
struct Crossings<'a> {
    outward: Vec<Crossing<'a>>,
    inward: Vec<Crossing<'a>>,
}

/// One partner beyond the border: how many concrete dependencies reach it,
/// and the rolled-up edge a row about it selects.
struct Crossing<'a> {
    partner: &'a ElementId,
    concrete: usize,
    /// The heaviest edge to the partner. A boundary can reach one partner
    /// through several of its parts, and a row selects a single edge: the
    /// heaviest is the one the canvas draws thickest.
    edge: &'a Relation,
}

/// Partner -> the concrete dependencies reaching it in total, what the
/// heaviest edge to it stands for, and that edge.
type Tally<'a> = BTreeMap<&'a ElementId, (usize, usize, &'a Relation)>;

fn crossings<'a>(view: &'a BoundaryView, inside: &BTreeSet<&ElementId>) -> Crossings<'a> {
    let mut outward = Tally::new();
    let mut inward = Tally::new();
    for (edge, concrete) in &view.provenance {
        let (side, partner) = match (inside.contains(&edge.from), inside.contains(&edge.to)) {
            (true, false) => (&mut outward, &edge.to),
            (false, true) => (&mut inward, &edge.from),
            _ => continue,
        };
        let entry = side.entry(partner).or_insert((0, 0, edge));
        entry.0 += concrete.len();
        if concrete.len() > entry.1 {
            entry.1 = concrete.len();
            entry.2 = edge;
        }
    }
    Crossings {
        outward: ranked(outward),
        inward: ranked(inward),
    }
}

fn ranked(tally: Tally<'_>) -> Vec<Crossing<'_>> {
    let mut ranked: Vec<Crossing<'_>> = tally
        .into_iter()
        .map(|(partner, (concrete, _, edge))| Crossing {
            partner,
            concrete,
            edge,
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.concrete
            .cmp(&a.concrete)
            .then_with(|| a.partner.cmp(b.partner))
    });
    ranked
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::RelationKind;
    use cutaway_lenses::{Cut, ResultKind, Switch, boundary_view};

    use super::*;
    use crate::fixture::{Nowhere, add, analyzer, depend, depends, graph_of, id};

    fn relate(graph: &mut ArchitectureGraph, from: &str, to: &str, kind: RelationKind) {
        graph
            .add_relation(Relation {
                from: id(from),
                to: id(to),
                kind,
            })
            .unwrap();
    }

    /// a ⊃ {a/one.rs, a/two.rs ⊃ a/two.rs#type:X}, b ⊃ {b/one.rs},
    /// c ⊃ {c/one.rs}. a/two.rs reaches b/one.rs twice, once through the
    /// type inside it; a/one.rs reaches b/one.rs and c/one.rs once each;
    /// b/one.rs reaches back into a/one.rs.
    fn graph() -> ArchitectureGraph {
        graph_of(
            &[
                "a",
                "b",
                "c",
                "a/one.rs",
                "a/two.rs",
                "b/one.rs",
                "c/one.rs",
                "a/two.rs#type:X",
            ],
            &[
                ("a", "a/one.rs"),
                ("a", "a/two.rs"),
                ("b", "b/one.rs"),
                ("c", "c/one.rs"),
                ("a/two.rs", "a/two.rs#type:X"),
            ],
            &[
                ("a/one.rs", "b/one.rs"),
                ("a/two.rs", "b/one.rs"),
                ("a/two.rs#type:X", "b/one.rs"),
                ("a/one.rs", "c/one.rs"),
                ("b/one.rs", "a/one.rs"),
            ],
        )
    }

    /// The cut the file-level tests read the fixtures at: every directory
    /// open, everything deeper closed.
    fn all_directories_open() -> Cut {
        let mut cut = Cut::whole();
        cut.open = ["a", "b", "c", "app", "engine", "store"]
            .into_iter()
            .map(id)
            .collect();
        cut
    }

    fn rows_of(view: &BoundaryView, id_text: &str) -> Connections {
        let labels = Labels::of(&view.graph);
        connection_rows(view, &labels, &id(id_text))
    }

    /// A row as the reader reads it: its glyph and its text, in one run.
    fn texts(rows: &[Row]) -> Vec<String> {
        rows.iter().map(Row::reading).collect()
    }

    /// Two partners named `one.rs` stand in one list, so each reads with
    /// the directory that holds it.
    fn in_b() -> String {
        "b/one.rs".to_owned()
    }

    fn in_c() -> String {
        "c/one.rs".to_owned()
    }

    #[test]
    fn a_boundary_lists_what_it_depends_on_apart_from_what_uses_it() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let connections = rows_of(&view, "a");
        assert_eq!(
            texts(&connections.depends_on),
            [
                format!("{} {} (3)", glyph::OUTWARD, in_b()),
                format!("{} {} (1)", glyph::OUTWARD, in_c())
            ],
            "one list answers what the boundary leans on"
        );
        assert_eq!(
            texts(&connections.used_by),
            [format!("{} {} (1)", glyph::INWARD, in_b())],
            "and the other answers what leans on it"
        );
    }

    #[test]
    fn a_boundary_nothing_crosses_lists_neither_way() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        assert!(
            rows_of(&view, "c/one.rs").depends_on.is_empty(),
            "c/one.rs is reached and reaches nothing"
        );
        assert!(!rows_of(&view, "c/one.rs").is_empty());
        assert!(
            rows_of(&view, "a/two.rs#type:X").is_empty(),
            "a boundary outside the picture's cut crosses nothing at all"
        );
    }

    #[test]
    fn a_frames_own_connections_list_beside_the_ones_of_its_parts() {
        let mut graph = graph();
        depend(&mut graph, "a", "c");
        let view = boundary_view(&graph, &all_directories_open()).unwrap();
        let rows = rows_of(&view, "a").depends_on;
        assert_eq!(
            texts(&rows),
            [
                format!("{} {} (3)", glyph::OUTWARD, in_b()),
                format!("{} c/ (1)", glyph::OUTWARD),
                format!("{} {} (1)", glyph::OUTWARD, in_c())
            ],
            "the edge attached to the frame itself is one row among the others"
        );
        assert_eq!(rows[1].target, Some(Selection::Edge(depends("a", "c"))));
    }

    #[test]
    fn a_connection_row_wears_the_ink_the_canvas_paints_it_in() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let connections = rows_of(&view, "a");
        let worn = |rows: &[Row]| -> Vec<(Option<&'static str>, Option<egui::Color32>)> {
            rows.iter().map(|row| (row.glyph, row.ink)).collect()
        };
        assert_eq!(
            worn(&connections.depends_on),
            [
                (Some(glyph::OUTWARD), Some(canvas::DEPENDENCY)),
                (Some(glyph::OUTWARD), Some(canvas::DEPENDENCY))
            ],
            "a row the selection depends on speaks in the dependency ink, whole"
        );
        assert_eq!(
            worn(&connections.used_by),
            [(Some(glyph::INWARD), Some(canvas::DEPENDENT))],
            "and a row that depends on the selection speaks in the other"
        );
    }

    #[test]
    fn a_row_that_answers_no_question_leaves_its_colour_to_the_theme() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let labels = Labels::of(&view.graph);
        for row in contents_rows(&view.graph, &labels, &id("a")) {
            assert_eq!(
                row.ink, None,
                "what a boundary holds is not one of the two answers a selection asks for"
            );
        }
    }

    #[test]
    fn a_connection_row_counts_every_concrete_dependency_behind_it() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let rows = rows_of(&view, "a/two.rs").depends_on;
        assert_eq!(
            texts(&rows),
            [format!("{} one.rs (2)", glyph::OUTWARD)],
            "the type inside a/two.rs counts toward the file that holds it"
        );
    }

    #[test]
    fn a_connection_row_selects_the_heaviest_edge_to_its_partner() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let rows = rows_of(&view, "a").depends_on;
        assert_eq!(
            rows[0].target,
            Some(Selection::Edge(depends("a/two.rs", "b/one.rs"))),
            "a reaches b/one.rs through both of its files"
        );
    }

    #[test]
    fn the_connections_of_a_leaf_are_the_edges_that_touch_it() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let connections = rows_of(&view, "a/one.rs");
        assert_eq!(
            texts(&connections.depends_on),
            [
                format!("{} {} (1)", glyph::OUTWARD, in_b()),
                format!("{} {} (1)", glyph::OUTWARD, in_c())
            ]
        );
        assert_eq!(
            texts(&connections.used_by),
            [format!("{} {} (1)", glyph::INWARD, in_b())]
        );
        assert_eq!(
            connections.used_by[0].target,
            Some(Selection::Edge(depends("b/one.rs", "a/one.rs")))
        );
    }

    #[test]
    fn two_partners_of_one_name_carry_the_directory_that_holds_them() {
        let mut graph = ArchitectureGraph::new();
        for directory in ["app", "engine", "store"] {
            let library = format!("{directory}/lib.rs");
            add(&mut graph, directory);
            add(&mut graph, &library);
            relate(&mut graph, directory, &library, RelationKind::Contains);
        }
        for partner in ["engine/lib.rs", "store/lib.rs"] {
            depend(&mut graph, "app/lib.rs", partner);
        }
        let view = boundary_view(&graph, &all_directories_open()).unwrap();
        assert_eq!(
            texts(&rows_of(&view, "app/lib.rs").depends_on),
            [
                format!("{} {} (1)", glyph::OUTWARD, "engine/lib.rs".to_owned()),
                format!("{} {} (1)", glyph::OUTWARD, "store/lib.rs".to_owned())
            ]
        );
    }

    #[test]
    fn a_frame_lists_the_boundaries_it_directly_holds() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        let labels = Labels::of(&view.graph);
        let rows = contents_rows(&view.graph, &labels, &id("a"));
        assert_eq!(
            texts(&rows),
            [
                format!("{} one.rs", glyph::FILE),
                format!("{} two.rs", glyph::FILE)
            ]
        );
        assert_eq!(rows[0].target, Some(Selection::Node(id("a/one.rs"))));
    }

    #[test]
    fn a_dependency_outside_every_boundary_leads_nowhere() {
        let mut graph = graph();
        add(&mut graph, "loose.rs#type:Stray");
        depend(&mut graph, "loose.rs#type:Stray", "b/one.rs");
        let mut cut = all_directories_open();
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::Types,
        });
        let view = boundary_view(&graph, &cut).unwrap();
        let rows = unscoped_rows(&view, &Labels::of(&graph));
        assert_eq!(
            texts(&rows),
            [format!("Stray {} one.rs", glyph::OUTWARD)],
            "a switched-off declaration nothing holds has no box to roll up into"
        );
        assert_eq!(rows[0].target, None);
    }

    fn origin(kind: DependencyKind) -> DependencyOrigin {
        DependencyOrigin {
            analyzer: analyzer(),
            kind,
        }
    }

    /// The fixture graph with every dependency read as an import, and the
    /// one from a/one.rs to b/one.rs read as a declared dependency too.
    fn witnessed_graph() -> ArchitectureGraph {
        let mut graph = graph();
        let dependencies: Vec<Relation> = graph
            .relations()
            .filter(|relation| relation.kind == RelationKind::DependsOn)
            .cloned()
            .collect();
        for relation in dependencies {
            graph
                .record_dependency(relation.from, relation.to, origin(DependencyKind::Import))
                .unwrap();
        }
        graph
            .record_dependency(
                id("a/one.rs"),
                id("b/one.rs"),
                origin(DependencyKind::Declared),
            )
            .unwrap();
        graph
    }

    fn provenance_of_a_to_b(plan: &cutaway_planning::Plan, cut: &Cut) -> Vec<Row> {
        let graph = witnessed_graph();
        let view = boundary_view(&graph, cut).unwrap();
        provenance_rows(
            &view,
            &graph,
            &Labels::of(&graph),
            &depends("a", "b"),
            cut,
            |dependency| planned(plan, dependency),
        )
    }

    #[test]
    fn a_concrete_dependency_leads_to_the_boundary_its_source_shows_up_as() {
        let rows = provenance_of_a_to_b(&cutaway_planning::Plan::new(), &Cut::whole());
        let in_a = "a/one.rs".to_owned();
        assert_eq!(
            texts(&rows),
            [
                format!("{in_a} {} {} (import, declared)", glyph::OUTWARD, in_b()),
                format!("two.rs {} {} (import)", glyph::OUTWARD, in_b()),
                format!("X {} {} (import)", glyph::OUTWARD, in_b())
            ]
        );
        for row in &rows {
            assert_eq!(row.target, Some(Selection::Node(id("a"))));
        }
    }

    #[test]
    fn a_partly_severed_connection_lists_which_dependencies_are_going() {
        let mut plan = cutaway_planning::Plan::new();
        plan.propose(cutaway_planning::ProposedChange::RemoveRelation(depends(
            "a/one.rs", "b/one.rs",
        )))
        .unwrap();
        let rows = provenance_of_a_to_b(&plan, &Cut::whole());
        let in_a = "a/one.rs".to_owned();
        assert_eq!(
            texts(&rows),
            [
                format!(
                    "(severed) {in_a} {} {} (import, declared)",
                    glyph::OUTWARD,
                    in_b()
                ),
                format!("two.rs {} {} (import)", glyph::OUTWARD, in_b()),
                format!("X {} {} (import)", glyph::OUTWARD, in_b())
            ]
        );
    }

    #[test]
    fn a_dependency_names_only_the_kinds_whose_switch_is_on() {
        let mut cut = Cut::whole();
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::Imports,
        });
        let rows = provenance_of_a_to_b(&cutaway_planning::Plan::new(), &cut);
        let in_a = "a/one.rs".to_owned();
        assert_eq!(
            texts(&rows),
            [format!("{in_a} {} {} (declared)", glyph::OUTWARD, in_b())],
            "with imports off only the declared dependency stands, and says so"
        );
    }

    fn witness(kinds: &[DependencyKind], cut: &Cut) -> Option<Witness> {
        let origins: BTreeSet<DependencyOrigin> = kinds.iter().copied().map(origin).collect();
        Witness::of(&origins, cut)
    }

    #[test]
    fn a_dependency_no_analyzer_witnessed_has_no_kind() {
        assert_eq!(witness(&[], &Cut::whole()), None);
    }

    #[test]
    fn a_dependency_the_plan_draws_says_so_and_names_no_kind() {
        let mut graph = witnessed_graph();
        add(&mut graph, "b/two.rs");
        relate(&mut graph, "b", "b/two.rs", RelationKind::Contains);
        let mut plan = cutaway_planning::Plan::new();
        plan.propose(cutaway_planning::ProposedChange::AddRelation(depends(
            "a/one.rs", "b/two.rs",
        )))
        .unwrap();
        let viewed = plan.viewed_architecture(&graph);
        let cut = Cut::whole();
        let view = boundary_view(&viewed, &cut).unwrap();
        let rows = provenance_rows(
            &view,
            &viewed,
            &Labels::of(&viewed),
            &depends("a", "b"),
            &cut,
            |dependency| planned(&plan, dependency),
        );
        let drawn = format!(
            "(planned addition) {} {} {}",
            "a/one.rs".to_owned(),
            glyph::OUTWARD,
            "b/two.rs".to_owned()
        );
        assert!(texts(&rows).contains(&drawn), "{:?}", texts(&rows));
    }

    #[test]
    fn a_dependency_reads_as_the_kind_it_was_witnessed_as() {
        let whole = Cut::whole();
        assert_eq!(
            witness(&[DependencyKind::Import], &whole).map(Witness::text),
            Some("import")
        );
        assert_eq!(
            witness(&[DependencyKind::Declared], &whole).map(Witness::text),
            Some("declared")
        );
        assert_eq!(
            witness(&[DependencyKind::Import, DependencyKind::Declared], &whole).map(Witness::text),
            Some("import, declared")
        );
    }

    #[test]
    fn a_kind_switched_off_drops_out_of_a_dependencys_kinds() {
        let both = [DependencyKind::Import, DependencyKind::Declared];
        let mut cut = Cut::whole();
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::DeclaredDependencies,
        });
        assert_eq!(witness(&both, &cut), Some(Witness::Import));
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::Imports,
        });
        assert_eq!(
            witness(&both, &cut),
            None,
            "a dependency every reading of which is off has no kind to tell"
        );
    }

    #[test]
    fn one_kind_read_by_two_analyzers_counts_while_either_is_on() {
        let origins = BTreeSet::from([
            origin(DependencyKind::Import),
            DependencyOrigin {
                analyzer: cutaway_architecture::AnalyzerName::new("Beta").unwrap(),
                kind: DependencyKind::Import,
            },
        ]);
        let mut cut = Cut::whole();
        cut.off.insert(Switch {
            analyzer: analyzer(),
            kind: ResultKind::Imports,
        });
        assert_eq!(Witness::of(&origins, &cut), Some(Witness::Import));
    }

    #[test]
    fn an_open_boundary_says_it_is_open() {
        assert_eq!(standing_line(true, false), "Open.");
    }

    #[test]
    fn a_closed_boundary_with_something_to_show_invites_opening() {
        assert_eq!(standing_line(false, true), "Closed. Expand to open.");
    }

    #[test]
    fn a_boundary_whose_opening_would_show_nothing_says_so() {
        assert_eq!(
            standing_line(false, false),
            "Closed - nothing more to show."
        );
    }

    #[test]
    fn a_closed_boundary_deepens_as_soon_as_it_can_open() {
        let view = boundary_view(&graph(), &Cut::whole()).unwrap();
        assert!(can_deepen(&view, &id("a")));
    }

    #[test]
    fn an_open_boundary_deepens_while_anything_inside_it_stands_closed() {
        let view = boundary_view(&graph(), &all_directories_open()).unwrap();
        assert!(
            can_deepen(&view, &id("a")),
            "a/two.rs is drawn closed over the type inside it"
        );
        assert!(
            !can_deepen(&view, &id("b")),
            "everything b holds is already drawn whole"
        );
    }

    #[test]
    fn a_boundary_open_to_its_depth_deepens_no_further() {
        let mut cut = all_directories_open();
        cut.open.insert(id("a/two.rs"));
        let view = boundary_view(&graph(), &cut).unwrap();
        assert!(!can_deepen(&view, &id("a")));
    }

    #[test]
    fn a_boundary_standing_at_the_border_of_a_focus_deepens_not_at_all() {
        let mut cut = all_directories_open();
        cut.focus(Some(id("a")));
        let view = boundary_view(&graph(), &cut).unwrap();
        assert!(view.stubs.contains(&id("b")));
        assert!(!can_deepen(&view, &id("b")));
    }

    #[test]
    fn a_directory_offers_directories_and_files_and_a_file_offers_types_and_functions() {
        assert_eq!(
            addable_kinds(ElementKind::Directory),
            &[PlannedKind::Directory, PlannedKind::File]
        );
        assert_eq!(
            addable_kinds(ElementKind::File),
            &[PlannedKind::Type, PlannedKind::Function]
        );
    }

    #[test]
    fn nothing_is_planned_inside_a_declaration() {
        for kind in [
            ElementKind::Module,
            ElementKind::Type,
            ElementKind::Function,
        ] {
            assert!(addable_kinds(kind).is_empty(), "{kind:?}");
        }
    }

    #[test]
    fn a_planned_split_names_every_element_it_becomes() {
        let graph = graph();
        assert_eq!(
            planned_modification(
                &ModificationKind::Split {
                    into: cutaway_planning::SplitParts::new(vec![
                        ElementName::new("engine").unwrap(),
                        ElementName::new("transport").unwrap(),
                    ])
                    .unwrap(),
                },
                &Labels::of(&graph)
            ),
            "Planned split into engine, transport."
        );
    }

    #[test]
    fn a_planned_merge_names_the_boundary_it_folds_into() {
        let graph = graph();
        assert_eq!(
            planned_modification(
                &ModificationKind::Merge { with: id("b") },
                &Labels::of(&graph)
            ),
            "Planned merge into b/."
        );
    }

    /// A session over [`graph`] with an empty plan, every directory closed.
    fn session() -> Session {
        Session::open(graph(), Vec::new(), &Plan::new(), Box::new(Nowhere))
    }

    /// The rows the panel lists behind the selected connection.
    fn listed_behind(session: &mut Session) -> Vec<String> {
        match &*session.told() {
            Panel::Edge(panel) => texts(&panel.provenance),
            _ => panic!("a connection stands selected"),
        }
    }

    #[test]
    fn the_rows_of_a_selected_connection_follow_an_edit_of_the_plan() {
        let mut session = session();
        let connection = depends("a", "b");
        session.select(Some(Selection::Edge(connection.clone())));
        assert!(
            listed_behind(&mut session)
                .iter()
                .all(|row| !row.starts_with("(severed)"))
        );

        session.sever(&connection);

        assert!(
            listed_behind(&mut session)
                .iter()
                .all(|row| row.starts_with("(severed)")),
            "the rows say what the plan says the moment the plan says it"
        );
    }

    #[test]
    fn the_standing_of_a_selected_box_follows_an_edit_of_the_plan() {
        let mut session = session();
        session.select(Some(Selection::Node(id("a"))));
        let standing = |session: &mut Session| match &*session.told() {
            Panel::Node(panel) => matches!(panel.plan, PlanLine::Removed { .. }),
            _ => panic!("a box stands selected"),
        };
        assert!(!standing(&mut session));

        session.plan_removal(&id("a"));

        assert!(
            standing(&mut session),
            "the box reads as planned for removal"
        );
    }

    #[test]
    fn the_panel_follows_the_selection() {
        let mut session = session();
        let selected = |session: &mut Session| match &*session.told() {
            Panel::Node(panel) => Some(panel.id.clone()),
            _ => None,
        };
        assert_eq!(selected(&mut session), None, "nothing is selected yet");

        session.select(Some(Selection::Node(id("a"))));
        assert_eq!(selected(&mut session), Some(id("a")));

        session.select(Some(Selection::Node(id("b"))));
        assert_eq!(selected(&mut session), Some(id("b")));
    }

    #[test]
    fn a_list_longer_than_the_cap_names_how_many_it_holds_back() {
        let rows: Vec<usize> = (0..ROW_LIMIT + 4).collect();
        let (shown, held_back) = capped(&rows);
        assert_eq!(shown.len(), ROW_LIMIT);
        assert_eq!(held_back, 4);

        let short: Vec<usize> = (0..3).collect();
        assert_eq!(capped(&short), (&short[..], 0));
    }
}
