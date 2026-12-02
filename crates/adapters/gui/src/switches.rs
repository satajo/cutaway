//! How the reader sets which results of which analyzer the picture shows,
//! and how deep its frontier reaches.
//!
//! The switches stand in a grid: one row per analyzer, one column per kind
//! of result, and a box in every cell whose pair the viewed graph holds a
//! result of. A pair the graph holds nothing of has no box, a kind no
//! analyzer offers has no column, and directories and files have no switch
//! at all: the tree is the structure of the picture. A row's head switches
//! the whole analyzer and a column's head switches the kind across every
//! analyzer, each in one act; a head reads as on while every switch under
//! it is on. Each kind owns one digit, 1 to 6 in the order the grid lists
//! the kinds, whichever columns a repository offers.
//!
//! The frontier steps through two buttons, answering to plus and minus. The
//! line beside them counts the open boundaries, so the reader sees how far
//! into the tree the picture reaches without moving anything.

use cutaway_architecture::AnalyzerName;
use cutaway_lenses::{Cut, ResultKind, Setting, Switch, Switchboard};
use eframe::egui;

/// One column of the grid: the kind of result it switches, the head it
/// carries, and the digit that switches it.
struct Column {
    kind: ResultKind,
    head: &'static str,
    digit: egui::Key,
}

/// Every column, in the order the grid lists them: the tree's own detail
/// first, the dependencies drawn over it after. Each kind owns its digit in
/// every repository, so a reader's hand learns the digits once; the grid
/// leaves out a column the graph offers nothing of, and its digit then
/// switches nothing.
const COLUMNS: [Column; 6] = [
    Column {
        kind: ResultKind::Marks,
        head: "Marks",
        digit: egui::Key::Num1,
    },
    Column {
        kind: ResultKind::Modules,
        head: "Inline modules",
        digit: egui::Key::Num2,
    },
    Column {
        kind: ResultKind::Types,
        head: "Types",
        digit: egui::Key::Num3,
    },
    Column {
        kind: ResultKind::Functions,
        head: "Functions",
        digit: egui::Key::Num4,
    },
    Column {
        kind: ResultKind::Imports,
        head: "Imports",
        digit: egui::Key::Num5,
    },
    Column {
        kind: ResultKind::DeclaredDependencies,
        head: "Declared dependencies",
        digit: egui::Key::Num6,
    },
];

/// Which switches one act flips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Flip {
    One(Switch),
    /// Every switch one analyzer offers.
    Analyzer(AnalyzerName),
    /// One kind of result across every analyzer offering it.
    Kind(ResultKind),
}

/// What a key or a toolbar button asks of the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    Flip(Flip),
    /// Open every boundary the picture offers to open.
    OpenLayer,
    /// Close the innermost open boundaries.
    CloseLayer,
}

/// Flips the switches one act names. A single switch turns over; a group
/// turns off while every switch of it is on, and on otherwise, so a group
/// left half on comes back whole first.
pub(crate) fn flip(cut: &mut Cut, board: &Switchboard, flip: &Flip) {
    match flip {
        Flip::One(switch) => {
            let setting = if cut.is_on(switch) {
                Setting::Off
            } else {
                Setting::On
            };
            cut.set(switch.clone(), setting);
        }
        Flip::Analyzer(analyzer) => {
            let setting = turned(cut, board.switches_of(analyzer));
            cut.set_analyzer(board, analyzer, setting);
        }
        Flip::Kind(kind) => {
            let setting = turned(cut, of_kind(board, *kind));
            cut.set_kind(board, *kind, setting);
        }
    }
}

/// Where a group of switches goes when its head is clicked.
fn turned<'b>(cut: &Cut, group: impl IntoIterator<Item = &'b Switch>) -> Setting {
    if all_on(cut, group) {
        Setting::Off
    } else {
        Setting::On
    }
}

fn all_on<'b>(cut: &Cut, group: impl IntoIterator<Item = &'b Switch>) -> bool {
    group.into_iter().all(|switch| cut.is_on(switch))
}

fn of_kind(board: &Switchboard, kind: ResultKind) -> impl Iterator<Item = &Switch> {
    board
        .switches()
        .iter()
        .filter(move |switch| switch.kind == kind)
}

/// The columns of the kinds the board offers at least one switch of, in the
/// order the grid lists them.
fn offered(board: &Switchboard) -> impl Iterator<Item = &'static Column> {
    COLUMNS
        .iter()
        .filter(|column| of_kind(board, column.kind).next().is_some())
}

/// The kind a digit switches on this board: the kind whose column the digit
/// belongs to, while the board offers that column, and None otherwise.
fn switched_by(board: &Switchboard, digit: egui::Key) -> Option<ResultKind> {
    offered(board)
        .find(|column| column.digit == digit)
        .map(|column| column.kind)
}

/// The panel holding the grid, under the toolbar. A graph no analyzer read
/// anything of offers no switch, and no panel stands for it. Answers with
/// what the reader flipped, and with None every other frame.
pub(crate) fn panel(ui: &mut egui::Ui, cut: &Cut, board: &Switchboard) -> Option<Flip> {
    if board.switches().is_empty() {
        return None;
    }
    egui::Panel::top("switches")
        .show(ui, |ui| {
            egui::CollapsingHeader::new("Switches")
                .default_open(true)
                .show(ui, |ui| grid(ui, cut, board))
                .body_returned
                .flatten()
        })
        .inner
}

/// The grid of switches. Answers with what the reader flipped, and with None
/// every other frame.
fn grid(ui: &mut egui::Ui, cut: &Cut, board: &Switchboard) -> Option<Flip> {
    let mut flipped = None;
    egui::Grid::new("switches").striped(true).show(ui, |ui| {
        ui.label("");
        for column in offered(board) {
            let clicked = ui
                .add(egui::Button::selectable(
                    all_on(cut, of_kind(board, column.kind)),
                    column.head,
                ))
                .on_hover_text(format!(
                    "Show or hide {} across every analyzer ({})",
                    column.head.to_lowercase(),
                    column.digit.name()
                ))
                .clicked();
            if clicked {
                flipped = Some(Flip::Kind(column.kind));
            }
        }
        ui.end_row();
        for analyzer in board.analyzers() {
            let clicked = ui
                .add(egui::Button::selectable(
                    all_on(cut, board.switches_of(analyzer)),
                    analyzer.as_str(),
                ))
                .on_hover_text(format!(
                    "Show or hide everything the {analyzer} analyzer read"
                ))
                .clicked();
            if clicked {
                flipped = Some(Flip::Analyzer(analyzer.clone()));
            }
            for column in offered(board) {
                let switch = Switch {
                    analyzer: analyzer.clone(),
                    kind: column.kind,
                };
                if !board.switches().contains(&switch) {
                    ui.label("");
                    continue;
                }
                let mut on = cut.is_on(&switch);
                if ui.checkbox(&mut on, "").changed() {
                    flipped = Some(Flip::One(switch));
                }
            }
            ui.end_row();
        }
    });
    flipped
}

/// The frontier buttons: the whole picture one layer deeper, or one layer
/// back. Answers with what the reader clicked, and with None every other
/// frame.
pub(crate) fn layer_buttons(ui: &mut egui::Ui) -> Option<Request> {
    let mut asked = None;
    if ui
        .button("Open a layer")
        .on_hover_text("Open every boundary the picture offers to open (+).")
        .clicked()
    {
        asked = Some(Request::OpenLayer);
    }
    if ui
        .button("Close a layer")
        .on_hover_text("Close the innermost open boundaries (-).")
        .clicked()
    {
        asked = Some(Request::CloseLayer);
    }
    asked
}

/// What this frame's keys ask of the picture, and None while they ask
/// nothing.
///
/// A digit typed into a note or a search is a digit rather than a command,
/// so the shell asks this only while no text field holds the keyboard and no
/// palette is open. The palette takes its own keys before this runs and
/// never asks for a digit, so the two never contend.
///
/// A digit answers to the kind it belongs to, and a digit whose kind the
/// board does not offer asks nothing: there is no switch for it to flip.
pub(crate) fn requested(ctx: &egui::Context, board: &Switchboard) -> Option<Request> {
    if ctx.text_edit_focused() {
        return None;
    }
    ctx.input_mut(|input| {
        COLUMNS
            .iter()
            .find_map(|column| {
                let kind = switched_by(board, column.digit)?;
                input
                    .consume_key(egui::Modifiers::NONE, column.digit)
                    .then_some(kind)
            })
            .map(|kind| Request::Flip(Flip::Kind(kind)))
            .or_else(|| {
                input
                    .consume_key(egui::Modifiers::NONE, egui::Key::Plus)
                    .then_some(Request::OpenLayer)
            })
            .or_else(|| {
                input
                    .consume_key(egui::Modifiers::NONE, egui::Key::Minus)
                    .then_some(Request::CloseLayer)
            })
    })
}

/// How far the frontier reaches, in one line. None while nothing is open: a
/// picture of closed boxes says so itself.
pub(crate) fn standing(open: usize) -> Option<String> {
    match open {
        0 => None,
        1 => Some("1 boundary open".to_owned()),
        several => Some(format!("{several} boundaries open")),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use cutaway_architecture::{AnalyzerName, ArchitectureGraph, DeclarationKind, Element};

    use super::*;
    use crate::fixture::{id, name};

    fn analyzer(text: &str) -> AnalyzerName {
        AnalyzerName::new(text).unwrap()
    }

    fn switch(analyzer_name: &str, kind: ResultKind) -> Switch {
        Switch {
            analyzer: analyzer(analyzer_name),
            kind,
        }
    }

    /// Alpha read a type and a function, Beta a type alone.
    fn board() -> Switchboard {
        let mut graph = ArchitectureGraph::new();
        for (text, kind, by) in [
            ("a.src#type:A", DeclarationKind::Type, "Alpha"),
            ("a.src#function:f", DeclarationKind::Function, "Alpha"),
            ("b.src#type:B", DeclarationKind::Type, "Beta"),
        ] {
            graph
                .add_element(Element::declaration(
                    id(text),
                    name("declared"),
                    kind,
                    Some(analyzer(by)),
                ))
                .unwrap();
        }
        Switchboard::of(&graph)
    }

    fn off(cut: &Cut) -> BTreeSet<Switch> {
        cut.off.clone()
    }

    #[test]
    fn flipping_one_switch_turns_it_over_and_back() {
        let mut cut = Cut::whole();
        let types = switch("Alpha", ResultKind::Types);
        flip(&mut cut, &board(), &Flip::One(types.clone()));
        assert_eq!(off(&cut), BTreeSet::from([types.clone()]));
        flip(&mut cut, &board(), &Flip::One(types));
        assert!(off(&cut).is_empty());
    }

    #[test]
    fn flipping_an_analyzer_switches_everything_it_offers_and_nothing_else() {
        let mut cut = Cut::whole();
        flip(&mut cut, &board(), &Flip::Analyzer(analyzer("Alpha")));
        assert_eq!(
            off(&cut),
            BTreeSet::from([
                switch("Alpha", ResultKind::Types),
                switch("Alpha", ResultKind::Functions)
            ])
        );
        assert!(cut.analyzer_is_off(&board(), &analyzer("Alpha")));
    }

    #[test]
    fn flipping_a_kind_switches_it_across_every_analyzer() {
        let mut cut = Cut::whole();
        flip(&mut cut, &board(), &Flip::Kind(ResultKind::Types));
        assert_eq!(
            off(&cut),
            BTreeSet::from([
                switch("Alpha", ResultKind::Types),
                switch("Beta", ResultKind::Types)
            ])
        );
    }

    #[test]
    fn a_group_left_half_on_comes_back_whole_first() {
        let mut cut = Cut::whole();
        flip(
            &mut cut,
            &board(),
            &Flip::One(switch("Alpha", ResultKind::Types)),
        );
        flip(&mut cut, &board(), &Flip::Kind(ResultKind::Types));
        assert!(
            off(&cut).is_empty(),
            "a kind partly off turns on across every analyzer"
        );
    }

    #[test]
    fn the_grid_offers_a_column_only_for_a_kind_the_graph_holds() {
        let columns: Vec<ResultKind> = offered(&board()).map(|column| column.kind).collect();
        assert_eq!(columns, [ResultKind::Types, ResultKind::Functions]);
    }

    #[test]
    fn each_digit_switches_its_own_kind_whichever_columns_come_before_it() {
        let board = board();
        assert_eq!(
            switched_by(&board, egui::Key::Num3),
            Some(ResultKind::Types),
            "types are the first column here and still answer to 3"
        );
        assert_eq!(
            switched_by(&board, egui::Key::Num4),
            Some(ResultKind::Functions)
        );
    }

    #[test]
    fn a_digit_whose_kind_the_graph_does_not_offer_switches_nothing() {
        let board = board();
        for digit in [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num5,
            egui::Key::Num6,
        ] {
            assert_eq!(switched_by(&board, digit), None, "{digit:?}");
        }
    }

    #[test]
    fn the_digits_run_one_to_six_in_the_order_of_the_columns() {
        let digits: Vec<&str> = COLUMNS.iter().map(|column| column.digit.name()).collect();
        assert_eq!(digits, ["1", "2", "3", "4", "5", "6"]);
    }

    #[test]
    fn a_graph_no_analyzer_read_offers_no_switch() {
        assert_eq!(offered(&Switchboard::default()).count(), 0);
    }

    #[test]
    fn a_picture_of_closed_boxes_counts_nothing() {
        assert_eq!(standing(0), None);
    }

    #[test]
    fn one_open_boundary_counts_in_the_singular() {
        assert_eq!(standing(1), Some("1 boundary open".to_owned()));
    }

    #[test]
    fn several_open_boundaries_count_in_the_plural() {
        assert_eq!(standing(3), Some("3 boundaries open".to_owned()));
    }
}
