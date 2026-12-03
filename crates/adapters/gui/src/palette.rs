//! The search palette: a name typed, and the picture opens where it lives.
//!
//! The palette asks the lens: the lens searches the whole architecture,
//! never the picture, and ranks what answers (see `cutaway_lenses::find`).
//! The palette shows the most direct answers one glance reads, each as the
//! element's own name, its kind, and the boxes above it; a directory found
//! by one of its marks says which mark answered, so the reader sees why the
//! row stands there. Accepting a row reveals the hit - the cut opens down to
//! it and switches on what hides it - and selects the box showing it.
//!
//! The rows are a pure function of the graph and the query. The painter at
//! the end of this file only shows what they answer.

use cutaway_architecture::{ArchitectureGraph, ElementId, ElementKind};
use cutaway_lenses::{AnsweredBy, Hit, find};
use eframe::egui;
use eframe::egui::text::{CCursor, CCursorRange};

use crate::derived::Derived;
use crate::glyph;
use crate::label::{self, Step, kind_symbol};

/// How many results one glance reads. Past this a reader types another
/// letter rather than looks further down.
const RESULT_LIMIT: usize = 12;

/// How wide the palette floats, in points.
const WIDTH: f32 = 460.0;

/// How far below the top of the canvas the palette floats.
const TOP_MARGIN: f32 = 24.0;

/// The palette between frames.
///
/// The query outlives a closing: a reader who searched for one boundary
/// searches near it again, so re-opening offers the last query with the
/// whole of it selected, and the first keystroke replaces it.
#[derive(Default)]
pub(crate) struct Palette {
    open: bool,
    query: String,
    /// Which result the keyboard points at, counted from the top.
    highlighted: usize,
    /// True for the single frame that opens the palette, which is when the
    /// field takes the keyboard and the old query becomes its selection.
    opening: bool,
    /// The results, by the scene they were found in and the query they
    /// answer. A search reads every element, so it runs when the reader
    /// types or the picture is rebuilt and not on every frame between.
    found: Derived<(u64, String), Vec<Found>>,
}

impl Palette {
    /// The results for the query of the moment, searched for in the graph
    /// the scene of `generation` is cut from.
    fn results(&mut self, graph: &ArchitectureGraph, generation: u64) -> &[Found] {
        let query = &self.query;
        self.found
            .of((generation, query.clone()), || results(graph, query))
    }

    /// Whether the palette holds the keyboard. What the shell does with a
    /// bare key depends on it: an open palette answers every one of them.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn open(&mut self) {
        self.open = true;
        self.opening = true;
        self.highlighted = 0;
    }

    fn close(&mut self) {
        self.open = false;
        self.opening = false;
    }
}

/// One result the palette offers.
struct Found {
    hit: Hit,
    /// The element's own name: a directory or a file as it is named on
    /// disk, a directory with a trailing slash, a declaration as its source
    /// names it.
    name: String,
    kind: ElementKind,
    /// The mark that answered, as a text beside the picture writes it, in
    /// its colour; None where the element's own name answered.
    mark: Option<(String, egui::Color32)>,
    /// The elements above it, outermost first, on one line. The root holds
    /// every result alike and is left out, so a result directly in the root
    /// carries an empty line.
    container: String,
}

/// The most direct answers to a query, as many as one glance reads, in the
/// order the lens ranks them.
fn results(graph: &ArchitectureGraph, query: &str) -> Vec<Found> {
    find(graph, query)
        .into_iter()
        .filter_map(|hit| {
            let element = graph.element(hit.id())?;
            let answering = match hit.answered_by() {
                AnsweredBy::Name => None,
                AnsweredBy::Mark(mark) => Some(mark),
            };
            Some(Found {
                name: label::written_name(element),
                kind: element.kind(),
                mark: answering.map(|mark| (label::mark_text(mark), label::mark_ink(mark))),
                container: container_of(graph, hit.id()),
                hit,
            })
        })
        .take(RESULT_LIMIT)
        .collect()
}

/// The names of the elements above one, outermost first. The root names the
/// whole repository, and a line that says it of every result says nothing,
/// so it stays out.
fn container_of(graph: &ArchitectureGraph, id: &ElementId) -> String {
    let root = ElementId::root();
    let steps: Vec<Step> = graph
        .ancestors_of(id)
        .filter(|frame| **frame != root)
        .filter_map(|frame| graph.element(frame))
        .map(Step::of)
        .collect();
    label::path(steps.iter().rev())
}

/// What a key asks of an open palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Close,
    Previous,
    Next,
    Accept,
}

/// The keys an open palette owns, and what each of them asks.
const COMMANDS: [(egui::Key, Command); 4] = [
    (egui::Key::Escape, Command::Close),
    (egui::Key::ArrowUp, Command::Previous),
    (egui::Key::ArrowDown, Command::Next),
    (egui::Key::Enter, Command::Accept),
];

/// What this frame's keys ask of the palette. Taking them here, before any
/// widget of the frame paints, is what keeps them the palette's own: an
/// arrow moves the highlighted row rather than the text cursor, and Escape
/// closes the palette without reaching anything behind it.
fn commands(ctx: &egui::Context) -> Vec<Command> {
    ctx.input_mut(|input| {
        COMMANDS
            .into_iter()
            .filter(|(key, _)| input.consume_key(egui::Modifiers::NONE, *key))
            .map(|(_, command)| command)
            .collect()
    })
}

/// Runs the palette for one frame: the keys that open, move and close it,
/// and the panel it floats over the canvas while open. Answers with the
/// hit the reader accepted, and with None every other frame.
///
/// `graph` is what the scene of `generation` is cut from: a new scene may
/// stand on a new graph, so the results are searched again for it.
pub(crate) fn show(
    ctx: &egui::Context,
    palette: &mut Palette,
    graph: &ArchitectureGraph,
    generation: u64,
    canvas: egui::Rect,
) -> Option<Hit> {
    // Ctrl+F opens the palette wherever the keyboard is, a half-written note
    // included: the combination edits no text in egui, and searching is the
    // way out of a picture too large to read by eye. A bare slash is an
    // ordinary character, so it opens the palette only while no text field
    // would otherwise swallow it.
    let opens = ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
        || (!ctx.text_edit_focused()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Slash)));
    if opens {
        palette.open();
    }
    if !palette.open {
        return None;
    }
    let asked = commands(ctx);
    if asked.contains(&Command::Close) {
        palette.close();
        return None;
    }

    // The palette belongs over the picture, not over the panels beside it.
    let over = if canvas.is_positive() {
        canvas
    } else {
        ctx.content_rect()
    };
    let opening = palette.opening;
    let painted = egui::Area::new(egui::Id::new("search palette"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(
            over.center().x - WIDTH / 2.0,
            over.top() + TOP_MARGIN,
        ))
        .constrain_to(ctx.content_rect())
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .show(ui, |ui| {
                    ui.set_width(WIDTH);
                    field(ui, palette);
                    let count = palette.results(graph, generation).len();
                    move_highlight(palette, &asked, count);
                    let unasked = palette.query.is_empty();
                    let highlighted = palette.highlighted;
                    rows(
                        ui,
                        unasked,
                        highlighted,
                        palette.results(graph, generation),
                        asked.contains(&Command::Accept),
                    )
                })
                .inner
        });

    // A click beside the palette is a click on something else, and that
    // answer replaces the question the palette asked. The frame that opens
    // it is exempt: the toolbar button is itself such a click.
    let clicked_beside = !opening
        && ctx.input(|input| {
            input.pointer.any_click()
                && input
                    .pointer
                    .interact_pos()
                    .is_none_or(|position| !painted.response.rect.contains(position))
        });
    let accepted = painted.inner;
    if accepted.is_some() || clicked_beside {
        palette.close();
    }
    accepted
}

/// The query field, which takes the keyboard the moment the palette opens.
fn field(ui: &mut egui::Ui, palette: &mut Palette) {
    let output = egui::TextEdit::singleline(&mut palette.query)
        .hint_text("Find a boundary by name or by mark")
        .desired_width(f32::INFINITY)
        .show(ui);
    if output.response.changed() {
        // A new query is a new question, so the answer to it starts at the
        // top.
        palette.highlighted = 0;
    }
    if !palette.opening {
        return;
    }
    palette.opening = false;
    // Focus lands on the next frame, so ask for that frame: the reader
    // pressed a key and must see a field ready for the next one.
    output.response.request_focus();
    ui.ctx().request_repaint();
    // The last query stands selected, so the first keystroke replaces it and
    // a reader who wanted it kept simply presses an arrow first.
    let whole = CCursorRange::two(CCursor::new(0), CCursor::new(palette.query.chars().count()));
    let mut state = output.state;
    state.cursor.set_char_range(Some(whole));
    state.store(ui.ctx(), output.response.id);
}

/// Moves the highlighted row, and keeps it on a row that exists: a shorter
/// answer to a longer query must never leave the highlight past its end.
fn move_highlight(palette: &mut Palette, asked: &[Command], results: usize) {
    palette.highlighted = palette.highlighted.min(results.saturating_sub(1));
    if asked.contains(&Command::Previous) {
        palette.highlighted = palette.highlighted.saturating_sub(1);
    }
    if asked.contains(&Command::Next) && palette.highlighted + 1 < results {
        palette.highlighted += 1;
    }
}

/// The results, and the one the reader accepted by key or by click.
/// `unasked` holds while the query is empty.
fn rows(
    ui: &mut egui::Ui,
    unasked: bool,
    highlighted: usize,
    found: &[Found],
    accept: bool,
) -> Option<Hit> {
    if found.is_empty() {
        ui.small(if unasked {
            "Type a name."
        } else {
            "No matches."
        });
        return None;
    }
    let mut accepted = accept
        .then(|| found.get(highlighted))
        .flatten()
        .map(|result| result.hit.clone());
    for (position, result) in found.iter().enumerate() {
        if row(ui, result, position == highlighted).clicked() {
            accepted = Some(result.hit.clone());
        }
    }
    ui.small(format!(
        "{}{} choose {} Enter opens {} Esc closes",
        glyph::KEY_UP,
        glyph::KEY_DOWN,
        glyph::HINT_STEP,
        glyph::HINT_STEP
    ));
    accepted
}

/// One result: what it is, what it is called, the mark that answered where
/// one did, and where it lives. The container reads dimmer than the name,
/// because the name is the answer and the container only tells two alike
/// names apart; the mark reads small, in its own colour, because it says why
/// the row answers rather than what it is.
fn row(ui: &mut egui::Ui, result: &Found, highlighted: bool) -> egui::Response {
    let width = ui.available_width();
    let mut atoms = egui::Atoms::new(format!("{} {}", kind_symbol(result.kind), result.name));
    if let Some((mark, ink)) = &result.mark {
        atoms.push_right(egui::RichText::new(mark.as_str()).small().color(*ink));
    }
    atoms.push_right(
        egui::RichText::new(result.container.as_str())
            .weak()
            .small(),
    );
    atoms.push_right(egui::Atom::grow());
    ui.add(
        egui::Button::selectable(highlighted, atoms)
            .truncate()
            .min_size(egui::vec2(width, 0.0)),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use cutaway_architecture::{Colour, Element, Mark, MarkLabel, PackageName};

    use super::*;
    use crate::fixture::{add, analyzer, contain, graph_of, id, name};

    /// The root ⊃ `inspection` ⊃ `inspection/ports` ⊃
    /// `inspection/ports/source_tree.rs` ⊃ the type `SourceTree`.
    fn graph() -> ArchitectureGraph {
        graph_of(
            &[
                ".",
                "inspection",
                "inspection/ports",
                "inspection/ports/source_tree.rs",
                "inspection/ports/source_tree.rs#type:SourceTree",
            ],
            &[
                (".", "inspection"),
                ("inspection", "inspection/ports"),
                ("inspection/ports", "inspection/ports/source_tree.rs"),
                (
                    "inspection/ports/source_tree.rs",
                    "inspection/ports/source_tree.rs#type:SourceTree",
                ),
            ],
            &[],
        )
    }

    fn found(graph: &ArchitectureGraph, query: &str) -> Vec<(ElementId, String)> {
        results(graph, query)
            .into_iter()
            .map(|found| (found.hit.id().clone(), found.name))
            .collect()
    }

    #[test]
    fn a_result_reads_under_the_name_the_element_carries() {
        assert_eq!(
            found(&graph(), "SourceTree").first(),
            Some(&(
                id("inspection/ports/source_tree.rs#type:SourceTree"),
                "SourceTree".to_owned()
            ))
        );
    }

    #[test]
    fn a_result_names_the_boxes_above_it_and_never_the_root() {
        let answers = results(&graph(), "SourceTree");
        assert_eq!(answers[0].container, "inspection/ports/source_tree.rs",);
        let top = results(&graph(), "inspection");
        assert_eq!(
            top[0].container, "",
            "an element straight in the root has nothing above it worth naming"
        );
    }

    #[test]
    fn the_palette_offers_no_more_results_than_one_glance_reads() {
        let mut graph = ArchitectureGraph::new();
        for number in 0..RESULT_LIMIT + 5 {
            add(&mut graph, &format!("planner{number}.txt"));
        }
        assert_eq!(results(&graph, "plan").len(), RESULT_LIMIT);
    }

    #[test]
    fn a_directory_found_by_its_mark_says_which_mark_answered() {
        let mut graph = graph_of(&[".", "inspection/ports"], &[], &[]);
        let mark = Mark {
            analyzer: analyzer(),
            label: MarkLabel::new("alpha package").unwrap(),
            package: PackageName::new("acme-inspection").unwrap(),
            colour: Colour {
                red: 200,
                green: 100,
                blue: 50,
            },
        };
        graph
            .add_element(Element::directory(
                id("inspection"),
                name("inspection"),
                BTreeSet::from([mark]),
            ))
            .unwrap();
        contain(&mut graph, ".", "inspection");
        contain(&mut graph, "inspection", "inspection/ports");

        let answers = results(&graph, "acme-inspection");
        assert_eq!(answers[0].hit.id(), &id("inspection"));
        assert_eq!(answers[0].name, "inspection/", "a mark never names the box");
        assert_eq!(
            answers[0].mark,
            Some((
                "alpha package acme-inspection".to_owned(),
                egui::Color32::from_rgb(200, 100, 50)
            ))
        );
        assert_eq!(
            results(&graph, "inspection")[0].mark,
            None,
            "a row its own name answers names no mark"
        );
    }

    #[test]
    fn an_empty_query_offers_nothing() {
        assert!(results(&graph(), "").is_empty());
    }

    fn offered(
        palette: &mut Palette,
        graph: &ArchitectureGraph,
        generation: u64,
    ) -> Vec<ElementId> {
        palette
            .results(graph, generation)
            .iter()
            .map(|found| found.hit.id().clone())
            .collect()
    }

    #[test]
    fn the_results_follow_the_query_as_it_is_typed() {
        let graph = graph();
        let mut palette = Palette {
            query: "SourceTree".to_owned(),
            ..Palette::default()
        };
        assert_eq!(
            offered(&mut palette, &graph, 1).first(),
            Some(&id("inspection/ports/source_tree.rs#type:SourceTree"))
        );

        palette.query = "ports".to_owned();
        assert_eq!(
            offered(&mut palette, &graph, 1).first(),
            Some(&id("inspection/ports"))
        );
    }

    #[test]
    fn the_results_follow_a_new_scene() {
        let mut palette = Palette {
            query: "planner".to_owned(),
            ..Palette::default()
        };
        assert!(offered(&mut palette, &graph(), 1).is_empty());

        let mut grown = graph();
        add(&mut grown, "planner.txt");
        assert_eq!(
            offered(&mut palette, &grown, 2),
            [id("planner.txt")],
            "a rebuilt scene is searched again"
        );
    }
}
